//! Persist a second operator's decision before attempting a wallet mutation.
//! A lost response or process crash must never authorize an automatic retry.
//! A profile change invalidates the maker's authorization even if access is later restored.
//! Another authorized operator may still close such an order without moving funds.
//! The durable claim is the point of authorization. Do not hold a transaction over HTTP.
//! A definitive rejection releases ordinary identifiers. Mock and demo receipts are single-use
//! across accounts and retain their reservation even if the reviewer rejects the draft.
use super::{
    field, fields, holds, invalid, query, reference, Actor, ApiError, ApiResult, State, UsdNanos,
};
use crate::Funding;
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection, PgPool};

mod recovery;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS console_approvals (
        id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
        requester TEXT NOT NULL REFERENCES console_accounts(account),
        requester_revision BIGINT NOT NULL CHECK (requester_revision > 0),
        request JSONB NOT NULL CHECK (jsonb_typeof(request)='object'
            AND request ? 'action' AND request ? 'account'
            AND request->>'action' IN ('credits','holds/settle','holds/release')),
        created_at BIGINT NOT NULL DEFAULT console_now_ms(),
        status TEXT NOT NULL DEFAULT 'pending'
            CHECK (status IN ('pending','uncertain','rejected','failed','applied')),
        reviewer TEXT REFERENCES console_accounts(account) CHECK (reviewer<>requester),
        reviewed_at BIGINT,
        CHECK ((status='pending') = (reviewer IS NULL)),
        CHECK ((status='pending') = (reviewed_at IS NULL))
    );
    ALTER TABLE console_approvals ADD COLUMN IF NOT EXISTS balance_before jsonb,
        ADD COLUMN IF NOT EXISTS balance_after jsonb;
    CREATE UNIQUE INDEX IF NOT EXISTS console_approval_credit
        ON console_approvals ((request->>'account'),(request->>'credit_id'))
        WHERE request->>'action'='credits' AND status IN ('pending','uncertain','applied');
    CREATE UNIQUE INDEX IF NOT EXISTS console_test_payment_receipt
        ON console_approvals (lower((request->>'credit_id') COLLATE \"C\"))
        WHERE request->>'action'='credits'
          AND lower((request->>'credit_id') COLLATE \"C\") ~ '^awx-(mock|demo)-[0-9a-f]{64}$';
    CREATE UNIQUE INDEX IF NOT EXISTS console_approval_hold
        ON console_approvals ((request->>'account'),(request->>'request_id'))
        WHERE request->>'action' IN ('holds/settle','holds/release')
          AND status IN ('pending','uncertain','applied');
";

pub(super) const BALANCES: &str = "SELECT row_to_json(t)::text FROM (
    SELECT id::text,request->>'account' AS account,status,requester,reviewer,balance_before,balance_after
    FROM console_approvals WHERE reviewed_at IS NOT NULL AND status<>'rejected'
    ORDER BY id DESC LIMIT 51 OFFSET $1
) t";

const LIST: &str = "SELECT row_to_json(t)::text FROM (
        SELECT a.id::text AS id,requester,reviewer,status,created_at,reviewed_at,request
        FROM console_approvals a ORDER BY a.id DESC LIMIT 51 OFFSET $1
    ) t";

pub(crate) async fn migrate(db: &PgPool) -> Result<(), ApiError> {
    let mut tx = db.begin().await?;
    sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

fn uncertain() -> ApiError {
    ApiError::new(503, "approval_uncertain")
}

pub(super) fn id(input: &Value) -> Result<i64, ApiError> {
    fields(input, &["id"])?;
    let value = field(input, "id")?;
    if value.starts_with('0') || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    value.parse().map_err(|_| invalid())
}

pub(super) fn check_test_payment(funding: Funding, input: &Value) -> Result<(), ApiError> {
    if funding == Funding::TestReceipts {
        return Ok(());
    }
    if let Some(reference) = input["credit_id"].as_str() {
        let normalized = reference.to_ascii_lowercase();
        if normalized
            .strip_prefix("awx-mock-")
            .or_else(|| normalized.strip_prefix("awx-demo-"))
            .is_some_and(|suffix| {
                suffix.len() == 64 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return Err(ApiError::new(403, "test_payment_disabled"));
        }
    }
    Ok(())
}

fn validate(input: &Value) -> Result<(), ApiError> {
    field(input, "account")?;
    let action = field(input, "action")?;
    if action == "credits" {
        fields(input, &["action", "account", "amount", "credit_id"])?;
        reference(input, "credit_id")?;
        if UsdNanos::parse(field(input, "amount")?)?.0 == 0 {
            return Err(invalid());
        }
        return Ok(());
    }
    fields(
        input,
        &[
            "action",
            "account",
            "request_id",
            "hold_id",
            "reference",
            "kind",
            "amount_nanos",
        ],
    )?;
    reference(input, "reference")?;
    field(input, "hold_id")?;
    field(input, "request_id")?;
    let kind = field(input, "kind")?;
    match (action, kind) {
        ("holds/release", "usage_unreadable" | "release_unfinished")
            if input["amount_nanos"].is_null() =>
        {
            Ok(())
        }
        ("holds/settle", "usage_unreadable" | "settle_unfinished") => {
            let raw = field(input, "amount_nanos")?;
            let amount = raw.parse::<i64>().map_err(|_| invalid())?;
            if !raw.bytes().all(|n| n.is_ascii_digit())
                || (amount == 0 && kind == "usage_unreadable")
            {
                return Err(invalid());
            }
            Ok(())
        }
        _ => Err(invalid()),
    }
}

async fn permitted(
    tx: &mut PgConnection,
    account: &str,
    username: Option<&str>,
) -> Result<Option<i64>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT profile_revision FROM console_accounts WHERE account=$1
         AND ($2::text IS NULL OR username=$2) AND role='admin' AND enabled AND provisioned
         AND operator_profile IN ('owner','finance') FOR SHARE",
    )
    .bind(account)
    .bind(username)
    .fetch_optional(tx)
    .await?)
}

async fn actor_revision(tx: &mut PgConnection, actor: &Actor) -> Result<i64, ApiError> {
    permitted(tx, &actor.account, Some(&actor.username))
        .await?
        .ok_or_else(|| ApiError::new(403, "forbidden"))
}

async fn request(state: &State, actor: &Actor, input: &Value) -> ApiResult {
    validate(input)?;
    check_test_payment(state.funding, input)?;
    let mut tx = state.db.begin().await?;
    let revision = actor_revision(&mut tx, actor).await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO console_approvals (requester,requester_revision,request)
            VALUES ($1,$2,$3::jsonb) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(&actor.account)
    .bind(revision)
    .bind(input.to_string())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::new(409, "approval_conflict"))?;
    tx.commit().await?;
    Ok(json!({"id":id.to_string(),"status":"pending"}))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Confirm,
    Reject,
    Recover,
}

#[cfg(test)]
async fn claim(state: &State, actor: &Actor, id: i64, confirm: bool) -> ApiResult {
    let mut conn = state.db.acquire().await?;
    authorize_order(
        state.funding,
        &mut conn,
        actor,
        id,
        if confirm {
            Action::Confirm
        } else {
            Action::Reject
        },
    )
    .await
    .map(|(input, _)| input)
}

async fn authorize_order(
    funding: Funding,
    conn: &mut PgConnection,
    actor: &Actor,
    id: i64,
    action: Action,
) -> Result<(Value, bool), ApiError> {
    let mut tx = conn.begin().await?;
    let (requester, revision, status, raw): (String, i64, String, String) = sqlx::query_as(
        "SELECT requester,requester_revision,status,request::text
         FROM console_approvals WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::new(404, "unknown_approval"))?;
    let expected = if action == Action::Recover {
        "uncertain"
    } else {
        "pending"
    };
    if status != expected {
        return Err(ApiError::new(409, "approval_closed"));
    }
    if requester == actor.account {
        return Err(ApiError::new(403, "self_approval"));
    }
    actor_revision(&mut tx, actor).await?;
    let can_retry = permitted(&mut tx, &requester, None).await? == Some(revision);
    if action == Action::Confirm && !can_retry {
        return Err(ApiError::new(403, "requester_forbidden"));
    }
    let input: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
    validate(&input)?;
    if action != Action::Reject {
        check_test_payment(funding, &input)?;
    }
    if action == Action::Recover {
        tx.commit().await?;
        return Ok((input, can_retry));
    }
    let updated = sqlx::query(
        "UPDATE console_approvals SET reviewer=$2,reviewed_at=console_now_ms(),status=$3,
           balance_before=CASE WHEN $3='uncertain' THEN (
             SELECT jsonb_build_object('at',console_now_ms(),'available',b.available::text,
                'held',b.held::text,'deposited',b.deposited::text)
             FROM balances b WHERE b.account=console_approvals.request->>'account' AND b.currency='usd'
           ) END
         WHERE id=$1 AND status='pending'",
    )
    .bind(id)
    .bind(&actor.account)
    .bind(if action == Action::Confirm {
        "uncertain"
    } else {
        "rejected"
    })
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(ApiError::new(409, "approval_closed"));
    }
    tx.commit().await?;
    Ok((input, can_retry))
}

async fn apply(state: &State, conn: &mut PgConnection, mut input: Value) -> Result<(), ApiError> {
    let action = input
        .as_object_mut()
        .and_then(|o| o.remove("action"))
        .ok_or_else(invalid)?;
    match action.as_str() {
        Some("credits") => {
            let receipt = super::credit_connected(state, &input, conn).await?;
            if !matches!(
                receipt["outcome"].as_str(),
                Some("applied" | "already_applied")
            ) {
                return Err(uncertain());
            }
        }
        Some("holds/settle") => {
            holds::resolve(state, &input, "/holds/settle").await?;
        }
        Some("holds/release") => {
            holds::resolve(state, &input, "/holds/release").await?;
        }
        _ => return Err(invalid()),
    }
    Ok(())
}

async fn decide(state: &State, actor: &Actor, id: i64, confirm: bool) -> ApiResult {
    process(
        state,
        actor,
        id,
        if confirm {
            Action::Confirm
        } else {
            Action::Reject
        },
    )
    .await
}

async fn process(state: &State, actor: &Actor, id: i64, action: Action) -> ApiResult {
    let mut lease = recovery::Lease::acquire(&state.db, id).await?;
    let result = execute(state, &mut lease.conn, actor, id, action).await;
    lease.release().await?;
    result
}

async fn execute(
    state: &State,
    conn: &mut PgConnection,
    actor: &Actor,
    id: i64,
    action: Action,
) -> ApiResult {
    let (input, can_retry) = authorize_order(state.funding, conn, actor, id, action).await?;
    if action == Action::Reject {
        return Ok(json!({"id":id.to_string(),"status":"rejected"}));
    }
    let outcome = if action == Action::Recover {
        recovery::reconcile(state, conn, &input, can_retry).await?;
        Ok(())
    } else {
        apply(state, conn, input.clone()).await
    };
    let status = match &outcome {
        Ok(()) => "applied",
        Err(e) if matches!(e.status, 404 | 409 | 422 | 429) => "failed",
        Err(_) => return Err(uncertain()),
    };
    let result = sqlx::query(
        "UPDATE console_approvals SET status=$2,
           balance_after=(SELECT jsonb_build_object('at',console_now_ms(),'available',b.available::text,
                'held',b.held::text,'deposited',b.deposited::text)
             FROM balances b WHERE b.account=console_approvals.request->>'account' AND b.currency='usd')
         WHERE id=$1 AND status='uncertain' AND (reviewer=$3 OR $4)
          AND request=$5::jsonb",
    )
    .bind(id)
    .bind(status)
    .bind(&actor.account)
    .bind(action==Action::Recover)
    .bind(input.to_string())
    .execute(conn)
    .await
    .map_err(|_| uncertain())?;
    if result.rows_affected() != 1 {
        return Err(uncertain());
    }
    outcome?;
    Ok(json!({"id":id.to_string(),"status":status}))
}

pub(super) async fn dispatch(
    state: &State,
    actor: &Actor,
    method: &str,
    path: &str,
    params: &str,
    body: &[u8],
) -> ApiResult {
    if !state.ops || actor.role != "admin" {
        return Err(ApiError::new(403, "forbidden"));
    }
    if path == "/approvals" && method == "GET" && body.is_empty() {
        return query::rows(&state.db, LIST, "approvals", params).await;
    }
    if method != "POST" || !params.is_empty() {
        return Err(invalid());
    }
    let data: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    match path {
        "/approvals/request" => request(state, actor, &data).await,
        "/approvals/reject" => decide(state, actor, id(&data)?, false).await,
        "/approvals/recover" => process(state, actor, id(&data)?, Action::Recover).await,
        "/approvals/confirm" => decide(state, actor, id(&data)?, true).await,
        _ => Err(ApiError::new(404, "not_found")),
    }
}

#[cfg(test)]
mod tests;
