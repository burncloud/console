use crate::{Actor, ApiError, ApiResult, State};
use serde_json::{json, Value};

pub(crate) mod admission;
pub(crate) mod approval;
mod health;
mod holds;
mod query;
mod reports;

#[cfg(test)]
pub(crate) use health::SCHEMA as HEALTH_SCHEMA;
pub(crate) use health::{start_monitor, Readiness};

fn invalid() -> ApiError {
    ApiError::new(422, "invalid_input")
}

fn fields(value: &Value, expected: &[&str]) -> Result<(), ApiError> {
    let Some(object) = value.as_object() else {
        return Err(invalid());
    };
    if object.len() != expected.len() || !expected.iter().all(|k| object.contains_key(*k)) {
        return Err(invalid());
    }
    Ok(())
}

fn field<'a>(input: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    input[name]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.trim() == *s && !s.contains(char::is_control) && s.len() <= 512
        })
        .ok_or_else(invalid)
}

fn reference<'a>(input: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    let id = field(input, name)?;
    if id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:/".contains(&c))
    {
        Ok(id)
    } else {
        Err(invalid())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UsdNanos(i64);

impl UsdNanos {
    fn parse(input: &str) -> Result<Self, ApiError> {
        let (whole, fraction) = match input.split_once('.') {
            Some((_, "")) => return Err(invalid()),
            Some(parts) => parts,
            None => (input, ""),
        };
        if whole.is_empty()
            || fraction.len() > 9
            || whole.len() > 10
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(invalid());
        }
        format!("{whole}{fraction:0<9}")
            .parse()
            .map(Self)
            .map_err(|_| invalid())
    }

    fn wire(self) -> Value {
        json!({"currency":"USD","minor_units":self.0})
    }
}

async fn credit(state: &State, input: &Value) -> ApiResult {
    approval::check_test_payment(crate::Funding::LegacyDirect, input)?;
    let mut conn = state.db.acquire().await?;
    credit_connected(state, input, &mut conn).await
}

pub(super) async fn credit_connected(
    state: &State,
    input: &Value,
    conn: &mut sqlx::PgConnection,
) -> ApiResult {
    fields(input, &["account", "amount", "credit_id"])?;
    let amount = UsdNanos::parse(field(input, "amount")?)?;
    if amount.0 == 0 {
        return Err(invalid());
    }
    let account = field(input, "account")?;
    let reference = reference(input, "credit_id")?;
    let opened: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM balances WHERE account=$1 AND currency='usd')",
    )
    .bind(account)
    .fetch_one(conn)
    .await?;
    if !opened {
        return Err(ApiError::new(409, "account_pending"));
    }
    let receipt = state
        .admin(
            "credits",
            json!({"account":account,"credit_id":reference,"amount":amount.wire()}),
        )
        .await?;
    if !matches!(
        receipt["outcome"].as_str(),
        Some("applied" | "already_applied")
    ) {
        return Err(ApiError::new(502, "invalid_credit_receipt"));
    }
    Ok(json!({"outcome":receipt["outcome"],"credit_id":reference}))
}

async fn status(state: &State, input: &Value) -> ApiResult {
    fields(input, &["account", "enabled"])?;
    let account = field(input, "account")?;
    let enabled = input["enabled"].as_bool().ok_or_else(invalid)?;
    let result =
        sqlx::query("UPDATE console_accounts SET enabled=$1 WHERE account=$2 AND role='customer'")
            .bind(enabled)
            .bind(account)
            .execute(&state.db)
            .await?;
    if result.rows_affected() != 1 {
        return Err(ApiError::new(404, "unknown_account"));
    }
    Ok(input.clone())
}

fn policy(input: &Value) -> ApiResult {
    fields(input, &["account", "key_id", "amount", "period", "rpm"])?;
    let rpm = if input["rpm"].is_null() {
        None
    } else {
        Some(
            input["rpm"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(invalid)?,
        )
    };
    let spend = if input["amount"].is_null() && input["period"].is_null() {
        Value::Null
    } else {
        let amount = UsdNanos::parse(field(input, "amount")?)?;
        let period = field(input, "period")?;
        if !matches!(period, "daily" | "monthly" | "lifetime") {
            return Err(invalid());
        }
        json!({"amount":amount.wire(),"period":period})
    };
    let account = field(input, "account")?;
    let id = field(input, "key_id")?;
    Ok(json!({"account":account,"key_id":id,"requests_per_minute":rpm,"spend":spend}))
}

async fn deactivate(state: &State, input: &Value, route: &str) -> ApiResult {
    fields(input, &["account", "key_id"])?;
    let id = field(input, "key_id")?;
    let found: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM api_keys WHERE account=$1 AND key_id=$2)")
            .bind(field(input, "account")?)
            .bind(id)
            .fetch_one(&state.identity)
            .await?;
    if !found {
        return Err(ApiError::new(404, "unknown_key"));
    }
    state.admin(route, json!({"key_id":id})).await
}

async fn catalog(state: &State, input: &Value) -> ApiResult {
    fields(input, &["channel", "model", "status", "updated_at"])?;
    let status = field(input, "status")?;
    let model = field(input, "model")?;
    let channel = field(input, "channel")?;
    if !matches!(status, "listed" | "delisted") {
        return Err(invalid());
    }
    let updated = input["updated_at"].as_i64().ok_or_else(invalid)?;
    let row:Option<(i64,i64)>=sqlx::query_as(
        "UPDATE catalog SET status=$4,
                updated_at=greatest(updated_at+1,floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint)
            WHERE model=$1 AND channel=$2 AND updated_at=$3 AND status<>$4
              AND ($4='delisted' OR (
                (NOT EXISTS(SELECT FROM catalog_feed_channels WHERE channel=$2)
                 OR EXISTS(SELECT FROM catalog_feed_names WHERE channel=$2 AND model=$1))
                AND COALESCE((SELECT input_currency='USD' AND cached_input_currency='USD' AND output_currency='USD'
                   AND input_minor>0 AND cached_input_minor BETWEEN 0 AND input_minor AND output_minor>0
                   FROM selling_price_versions WHERE channel=$2 AND model=$1
                   AND effective_at<=FLOOR(EXTRACT(EPOCH FROM statement_timestamp())*1000)::bigint
                   ORDER BY effective_at DESC LIMIT 1),false)))
              AND updated_at<9223372036854775807
            RETURNING max_output_tokens, updated_at")
        .bind(model).bind(channel).bind(updated).bind(status).fetch_optional(&state.db).await?;
    let (tokens, revision) = row.ok_or_else(|| ApiError::new(409, "stale_listing"))?;
    Ok(
        json!({"model":model,"channel":channel,"status":status,"max_output_tokens":tokens,"updated_at":revision}),
    )
}

async fn change(state: &State, path: &str, body: &[u8]) -> ApiResult {
    let data: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    match path {
        "/credits" => credit(state, &data).await,
        "/accounts/status" => status(state, &data).await,
        "/keys/limits" => {
            state.admin("keys/limits", policy(&data)?).await?;
            Ok(data)
        }
        "/keys/disable" => deactivate(state, &data, "keys/disable").await,
        "/keys/revoke" => deactivate(state, &data, "keys/revoke").await,
        "/catalog" => catalog(state, &data).await,
        "/price-reviews/confirm" | "/price-reviews/reject" => {
            fields(&data, &["id"])?;
            field(&data, "id")?;
            state.admin(path.trim_start_matches('/'), data).await
        }
        "/holds/settle" | "/holds/release" => holds::resolve(state, &data, path).await,
        _ => Err(ApiError::new(404, "not_found")),
    }
}

pub(crate) async fn dispatch(
    state: &State,
    actor: &Actor,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
) -> ApiResult {
    if path == "/access" && method == "GET" && body.is_empty() && query.is_empty() {
        return Ok(json!({"profile":crate::access::profile(state,actor).await?}));
    }
    crate::access::authorize(state, actor, method, path).await?;
    if matches!(path, "/token-gate" | "/alerts" | "/alerts/ack") {
        return admission::dispatch(state, actor, method, path, query, body).await;
    }
    if matches!(path, "/credits" | "/holds/settle" | "/holds/release")
        && state.funding != crate::Funding::LegacyDirect
    {
        return Err(ApiError::new(403, "approval_required"));
    }
    if matches!(
        path,
        "/approvals"
            | "/approvals/request"
            | "/approvals/confirm"
            | "/approvals/reject"
            | "/approvals/recover"
    ) {
        if state.funding == crate::Funding::LegacyDirect {
            return Err(ApiError::new(403, "forbidden"));
        }
        return approval::dispatch(state, actor, method, path, query, body).await;
    }
    if path == "/operators" && method == "GET" && body.is_empty() {
        return crate::access::list(state, query).await;
    }
    if path == "/operators/profile" && method == "POST" && query.is_empty() {
        return crate::access::set(state, body).await;
    }
    match method {
        "GET" if body.is_empty() => query::read(state, path, query).await,
        "POST" if path.starts_with("/reports/") && query.is_empty() => {
            reports::read(&state.db, path, body).await
        }
        "POST" if query.is_empty() => change(state, path, body).await,
        _ => Err(invalid()),
    }
}

#[cfg(test)]
async fn isolated_pool() -> (sqlx::PgPool, crate::test_database::Database) {
    let database = crate::test_database::acquire();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET search_path TO pg_temp")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(&database.url)
        .await
        .unwrap();
    (pool, database)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_usd() {
        for (s, n) in [
            ("1", 1_000_000_000),
            ("0.000000001", 1),
            ("15.3", 15_300_000_000),
            ("9223372036.854775807", i64::MAX),
        ] {
            assert_eq!(UsdNanos::parse(s).ok(), Some(UsdNanos(n)));
        }
        for s in [
            "",
            "0.",
            "1e4",
            "1.001.2",
            "12.9999999999",
            " 2",
            "-1",
            "+2",
            "9223372036.854775808",
            "NaN",
        ] {
            assert!(UsdNanos::parse(s).is_err());
        }
    }

    #[test]
    fn zero_limit_is_distinct_from_none() {
        let mut input =
            json!({"account":"user","key_id":"a","rpm":0,"amount":"0","period":"daily"});
        let p = policy(&input).unwrap();
        assert_eq!(p["requests_per_minute"], 0);
        assert_eq!(p["spend"]["amount"]["minor_units"], 0);
        input["rpm"] = Value::Null;
        input["amount"] = Value::Null;
        assert!(policy(&input).is_err());
        input["period"] = Value::Null;
        assert!(policy(&input).unwrap()["spend"].is_null());
        input["rpm"] = json!(4_294_967_296u64);
        assert!(policy(&input).is_err());
        input["rpm"] = Value::Null;
        input["hash"] = json!("ignored");
        assert!(policy(&input).is_err());
        input.as_object_mut().unwrap().remove("hash");
        input.as_object_mut().unwrap().remove("amount");
        assert!(policy(&input).is_err());
    }

    #[tokio::test]
    async fn concurrent_catalog_changes_require_the_same_approved_revision() {
        use sqlx::{postgres::PgPoolOptions, AssertSqlSafe};
        let database = crate::test_database::acquire();
        let db = PgPoolOptions::new()
            .max_connections(2)
            .connect(&database.url)
            .await
            .unwrap();
        let mut first = db.acquire().await.unwrap();
        let mut second = db.acquire().await.unwrap();
        let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *first)
            .await
            .unwrap();
        let schema = format!("ops_catalog_{backend}");
        sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&mut *first)
            .await
            .unwrap();
        for conn in [&mut *first, &mut *second] {
            sqlx::query("SELECT set_config('search_path',$1,false)")
                .bind(&schema)
                .execute(conn)
                .await
                .unwrap();
        }
        sqlx::raw_sql("CREATE TABLE catalog(model text,channel text,status text,max_output_tokens bigint,updated_at bigint,
                          PRIMARY KEY(model,channel));
           CREATE TABLE catalog_feed_names(channel text,model text);
           CREATE TABLE catalog_feed_channels(channel text);
           CREATE TABLE selling_price_versions(channel text,model text,effective_at bigint,
             input_minor bigint,cached_input_minor bigint,output_minor bigint,
             input_currency text,cached_input_currency text,output_currency text);
           INSERT INTO selling_price_versions VALUES ('approved','model',1,10,5,20,'USD','USD','USD');
           INSERT INTO catalog VALUES('model','approved','listed',123,9223372036854775805);")
            .execute(&mut *first).await.unwrap();
        drop((first, second));
        let state = crate::test_state(db, true);
        let mut change = json!({"model":"model","channel":"approved","updated_at":i64::MAX-2,"status":"delisted"});
        let (a, b) = tokio::join!(catalog(&state, &change), catalog(&state, &change));
        let success = match (a, b) {
            (Ok(row), Err(err)) | (Err(err), Ok(row)) => {
                assert_eq!(err, ApiError::new(409, "stale_listing"));
                row
            }
            _ => panic!("one writer must win"),
        };
        assert_eq!(
            success,
            json!({"model":"model","channel":"approved","status":"delisted","max_output_tokens":123,"updated_at":i64::MAX-1})
        );
        change["status"] = json!("listed");
        let conflict = Err(ApiError::new(409, "stale_listing"));
        assert_eq!(catalog(&state, &change).await, conflict);
        change["updated_at"] = success["updated_at"].clone();
        assert_eq!(
            catalog(&state, &change).await.unwrap()["updated_at"],
            i64::MAX
        );
        change["updated_at"] = json!(i64::MAX);
        change["status"] = json!("delisted");
        assert_eq!(catalog(&state, &change).await, conflict);
        sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&state.db)
            .await
            .unwrap();
    }
}
