//! Audited, read-only queries. The operator grant is checked before decoding filters.
use super::{invalid, ApiError, ApiResult};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    since_ms: i64,
    until_ms: i64,
    account: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Price {
    platform: String,
    model: String,
    at_ms: i64,
}

fn label(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b))
}

const AUDIT:&str="SELECT row_to_json(x)::text FROM (
  SELECT id::text AS audit_id,at,NULLIF(account,'') AS actor,action,status,
         (regexp_match(target,'(?:^| )account=(u_[0-9a-f]{32}|ops_[0-9a-f]{32})(?: |$)'))[1] AS target
    FROM console_audit WHERE at >= $1 AND at < $2 AND status <> 0
    ORDER BY at,id LIMIT 501) x";

const FAILURES: &str = "SELECT row_to_json(x)::text FROM (
  SELECT a.request, a.channel, r.recorded_ms AS at
    FROM relay_attempts a JOIN relay_attempt_responses r USING(trace)
   WHERE r.recorded_ms >= $1 AND r.recorded_ms < $2 AND a.account=$3
     AND r.status >= 300 AND NOT r.local_rejection
   ORDER BY r.recorded_ms,a.ordinal LIMIT 501) x";

const OFFICIAL: &str = "SELECT row_to_json(x)::text FROM (
  SELECT platform,model,effective_at,input_currency AS currency,
         input_minor::text AS input,cached_input_minor::text AS cached,output_minor::text AS output
    FROM official_price_versions
   WHERE platform=$1 AND model=$2 AND effective_at <= $3
   ORDER BY effective_at DESC LIMIT 1) x";

fn decode(raw: &str) -> ApiResult {
    serde_json::from_str(raw).map_err(|_| ApiError::new(503, "invalid_record"))
}

pub(super) async fn read(db: &PgPool, path: &str, body: &[u8]) -> ApiResult {
    if path == "/reports/official" {
        let p: Price = serde_json::from_slice(body).map_err(|_| invalid())?;
        if !label(&p.platform) || !label(&p.model) || p.at_ms < 0 {
            return Err(invalid());
        }
        let result: Option<String> = sqlx::query_scalar(OFFICIAL)
            .bind(p.platform)
            .bind(p.model)
            .bind(p.at_ms)
            .fetch_optional(db)
            .await?;
        return Ok(json!({"price":result.as_deref().map(decode).transpose()?}));
    }
    let q: Window = serde_json::from_slice(body).map_err(|_| invalid())?;
    if q.since_ms < 0 || q.until_ms <= q.since_ms || q.until_ms - q.since_ms > 31 * 86_400_000 {
        return Err(invalid());
    }
    let rows: Vec<String> = match (path, q.account) {
        ("/reports/audit", None) => {
            sqlx::query_scalar(AUDIT)
                .bind(q.since_ms)
                .bind(q.until_ms)
                .fetch_all(db)
                .await?
        }
        ("/reports/failures", Some(account)) if label(&account) => {
            sqlx::query_scalar(FAILURES)
                .bind(q.since_ms)
                .bind(q.until_ms)
                .bind(account)
                .fetch_all(db)
                .await?
        }
        _ => return Err(invalid()),
    };
    if rows.len() > 500 {
        return Err(ApiError::new(422, "narrow_window"));
    }
    let items = rows
        .iter()
        .map(|row| decode(row))
        .collect::<Result<Vec<Value>, _>>()?;
    Ok(json!({"items":items}))
}
