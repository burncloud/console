//! One durable admission per account and external idempotency key.
//! Wallet evidence takes precedence. Without a hold, only an explicit
//! pre-dispatch rejection resolves an admission. Never retry to infer status.
use super::{unavailable, ApiError, Context, Response, SHA256};
use axum::body::Body;
use serde_json::json;
use sqlx::{PgPool, Row};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS console_chat_submissions (
    account TEXT NOT NULL,
    request TEXT NOT NULL,
    body_digest BYTEA NOT NULL CHECK(octet_length(body_digest)=32),
    submitted_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY(account,request)
);
ALTER TABLE console_chat_submissions ADD COLUMN IF NOT EXISTS rejected_http INTEGER
    CHECK(rejected_http IN (400,401,402,403,404,429));";

pub(crate) fn valid(id: &str) -> bool {
    id.strip_prefix("bc_").is_some_and(|s| {
        matches!(s.len(), 32 | 43)
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

struct Record {
    original: Option<Vec<u8>>,
    status: &'static str,
    review: Option<(i64, bool)>,
}

async fn read(db: &PgPool, account: &str, id: &str) -> Result<Record, ApiError> {
    let row = sqlx::query(
        "SELECT t.due_ms, t.due_ms<=floor(extract(epoch FROM statement_timestamp())*1000) AS overdue,
                s.body_digest, s.rejected_http IS NOT NULL AS rejected,
                h.state, u.request IS NOT NULL AS metered
         FROM (SELECT $1::text AS account,$2::text AS request) q
         LEFT JOIN console_chat_submissions s USING(account,request)
         LEFT JOIN holds h USING(account,request)
         LEFT JOIN relay_console_usage u USING(account,request)
         CROSS JOIN LATERAL (
            SELECT least(floor(extract(epoch FROM s.submitted_at)*1000)::bigint,
                   CASE WHEN h.created_at>=0 THEN h.created_at END)+86400000 AS due_ms
         ) t
         WHERE s.request IS NOT NULL OR h.request IS NOT NULL",
    )
    .bind(account)
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::new(404, "request_not_found"))?;
    let status = match (
        row.try_get::<Option<&str>, _>("state")?,
        row.try_get::<bool, _>("metered")?,
    ) {
        (Some("settled"), true) => "settled",
        (Some("released"), _) => "released",
        (None, false) if row.try_get::<bool, _>("rejected")? => "rejected",
        _ => "pending_review",
    };
    Ok(Record {
        original: row.try_get("body_digest")?,
        review: row
            .try_get::<Option<i64>, _>("due_ms")?
            .zip(row.try_get("overdue")?),
        status,
    })
}

fn response(
    id: &str,
    status: &str,
    review: Option<(i64, bool)>,
    error: Option<(u16, &str)>,
) -> Result<Response, ApiError> {
    let location = format!("/v1/requests/{id}");
    let mut body = json!({"request_id":id,"status":status,"status_url":location});
    if status == "pending_review" {
        if let Some((due, overdue)) = review {
            body["review_deadline_unix_ms"] = json!(due);
            body["review_overdue"] = json!(overdue);
        }
    }
    let http = if let Some((http, code)) = error {
        body["error"] = json!({"code":code,"message":"Check the original request status. No output is replayed."});
        http
    } else {
        200
    };
    Response::builder()
        .status(http)
        .header("content-type", "application/json")
        .header("location", location)
        .header("x-request-id", id)
        .body(Body::from(body.to_string()))
        .map_err(|_| unavailable())
}

pub(super) async fn status(db: &PgPool, account: &str, id: &str) -> Result<Response, ApiError> {
    let record = read(db, account, id).await?;
    response(id, record.status, record.review, None)
}

pub(super) async fn uncertain(
    db: &PgPool,
    account: &str,
    id: &str,
    http: u16,
) -> Result<Response, ApiError> {
    let review = read(db, account, id)
        .await
        .ok()
        .and_then(|record| record.review);
    response(
        id,
        "pending_review",
        review,
        Some((http, "delivery_unconfirmed")),
    )
}

pub(super) async fn received(
    db: &PgPool,
    account: &str,
    id: &str,
    reply: Response,
) -> Result<Response, ApiError> {
    let http = reply.status().as_u16();
    if matches!(http, 400..=404 | 429) {
        let saved = sqlx::query(
            "UPDATE console_chat_submissions SET rejected_http=$3
             WHERE account=$1 AND request=$2 AND rejected_http IS NULL
               AND NOT EXISTS (SELECT FROM holds WHERE account=$1 AND request=$2)
               AND NOT EXISTS (SELECT FROM relay_console_usage WHERE account=$1 AND request=$2)",
        )
        .bind(account)
        .bind(id)
        .bind(i32::from(http))
        .execute(db)
        .await;
        if saved.is_err() {
            return uncertain(db, account, id, 503).await;
        }
    }
    Ok(reply)
}

pub(super) async fn claim(
    db: &PgPool,
    account: &str,
    id: &str,
    body: &[u8],
) -> Result<Option<Response>, ApiError> {
    let mut hash = Context::new(&SHA256);
    hash.update(id.as_bytes());
    hash.update(body);
    let fingerprint = hash.finish();
    let result = sqlx::query(
        "INSERT INTO console_chat_submissions(account,request,body_digest)
         SELECT $1,$2,$3 WHERE NOT EXISTS (SELECT FROM holds WHERE account=$1 AND request=$2)
         ON CONFLICT(account,request) DO NOTHING",
    )
    .bind(account)
    .bind(id)
    .bind(fingerprint.as_ref())
    .execute(db)
    .await?;
    if result.rows_affected() == 1 {
        return Ok(None);
    }
    let record = read(db, account, id).await?;
    let code = match record.original.as_deref() {
        Some(old) if old != fingerprint.as_ref() => "idempotency_conflict",
        _ => "request_already_submitted",
    };
    response(id, record.status, record.review, Some((409, code))).map(Some)
}

#[cfg(test)]
pub(super) mod tests;
