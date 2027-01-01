//! Read-only device offers come from the trusted inventory. A customer can
//! accept one immutable snapshot once. This service never executes commands.
use super::{invalid, parse, ApiError, ApiResult};
use ring::digest::{digest, SHA256};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::fmt::Write;

#[path = "../../web/local_plan.rs"]
mod plan;

#[cfg(target_os = "linux")]
pub(crate) mod authority;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS console_local_offers (
    intent TEXT PRIMARY KEY CHECK (intent ~ '^[0-9a-f]{32}$'),
    account TEXT NOT NULL, device TEXT NOT NULL, alias TEXT NOT NULL, hardware TEXT NOT NULL,
    model TEXT NOT NULL, revision TEXT NOT NULL, file_hashes TEXT[] NOT NULL,
    cached BIGINT NOT NULL, free_bytes BIGINT NOT NULL, required_bytes BIGINT NOT NULL,
    license TEXT NOT NULL, expires_at TIMESTAMPTZ NOT NULL, revoked BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE (account, intent)
);
ALTER TABLE console_local_offers
 ADD COLUMN IF NOT EXISTS receive_key BYTEA,
 ADD COLUMN IF NOT EXISTS assignment_epoch BIGINT,
 ADD COLUMN IF NOT EXISTS deployment_generation BIGINT,
 ADD COLUMN IF NOT EXISTS seed_roots TEXT[],
 ADD COLUMN IF NOT EXISTS seed_nodes TEXT[],
 ADD COLUMN IF NOT EXISTS receive_seconds BIGINT NOT NULL DEFAULT 600 CHECK(receive_seconds BETWEEN 60 AND 7200),
 ADD COLUMN IF NOT EXISTS receive_approved BOOLEAN NOT NULL DEFAULT false;
CREATE TABLE IF NOT EXISTS console_local_tasks (
    task BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account TEXT NOT NULL, intent TEXT NOT NULL UNIQUE, snapshot TEXT NOT NULL,
    confirmed_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (account,intent) REFERENCES console_local_offers(account,intent)
);";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    intent: String,
    fingerprint: String,
    confirmed: bool,
}

fn valid_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn snapshot(row: &sqlx::postgres::PgRow) -> Result<Option<(Value, String)>, ApiError> {
    let cached: i64 = row.try_get("cached")?;
    let free: i64 = row.try_get("free_bytes")?;
    let required: i64 = row.try_get("required_bytes")?;
    let hashes: Vec<String> = row.try_get("file_hashes")?;
    if row.try_get::<&str, _>("model")? != plan::MODEL
        || row.try_get::<&str, _>("revision")? != plan::REVISION
        || hashes != plan::FILES.map(|f| f.2)
        || !(0..=plan::TOTAL).contains(&cached)
        || required < plan::TOTAL - cached
        || required <= 0
        || free < required
    {
        return Ok(None);
    }
    let mut data = json!({
        "model":plan::MODEL,"revision":plan::REVISION,"files":plan::FILES,
        "cached":cached,"required":required,"free":free,
        "expires":row.try_get::<i64,_>("expires")?,
        "upload":false,"paid_jobs":false,"price":0
    });
    for field in ["intent", "device", "alias", "hardware", "license"] {
        let text = row.try_get::<&str, _>(field)?;
        if text.trim().is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
            return Ok(None);
        }
        data[field] = json!(text);
    }
    let account = row.try_get::<&str, _>("account")?;
    let bytes = if row.try_get::<bool, _>("receive_approved")? {
        json!([
            account,
            data,
            "receive/v1",
            row.try_get::<Option<Vec<u8>>, _>("receive_key")?,
            row.try_get::<Option<i64>, _>("assignment_epoch")?,
            row.try_get::<Option<i64>, _>("deployment_generation")?,
            row.try_get::<Option<Vec<String>>, _>("seed_roots")?,
            row.try_get::<Option<Vec<String>>, _>("seed_nodes")?,
            row.try_get::<i64, _>("receive_seconds")?
        ])
    } else {
        json!([account, data])
    }
    .to_string();
    let hash =
        digest(&SHA256, bytes.as_bytes())
            .as_ref()
            .iter()
            .fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            });
    Ok(Some((data, hash)))
}

const SELECT: &str = "SELECT o.*,floor(extract(epoch from o.expires_at)*1000)::bigint AS expires
    FROM console_local_offers o WHERE o.account=$1 AND NOT o.revoked AND o.expires_at>clock_timestamp()";

pub(super) async fn list(db: &PgPool, account: &str) -> ApiResult {
    let sql = format!(
        "{SELECT} AND NOT EXISTS(SELECT FROM console_local_tasks t WHERE t.intent=o.intent)
        ORDER BY o.expires_at DESC, o.intent LIMIT 32"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(account)
        .fetch_all(db)
        .await?;
    let mut offers = Vec::new();
    for row in &rows {
        if let Some((mut data, hash)) = snapshot(row)? {
            data["fingerprint"] = json!(hash);
            offers.push(data);
        }
    }
    let tasks: Vec<String> = sqlx::query_scalar(
        "SELECT task::text FROM console_local_tasks WHERE account=$1 ORDER BY task DESC LIMIT 32",
    )
    .bind(account)
    .fetch_all(db)
    .await?;
    Ok(json!({"offers":offers,"tasks":tasks}))
}

pub(super) async fn confirm(db: &PgPool, account: &str, body: &[u8]) -> ApiResult {
    let ack: Approval = parse(body)?;
    if !ack.confirmed || !valid_hex(&ack.intent, 32) || !valid_hex(&ack.fingerprint, 64) {
        return Err(invalid());
    }
    let stale = || ApiError::new(409, "stale_deployment");
    let mut tx = db.begin().await?;
    let sql = format!("{SELECT} AND o.intent=$2 FOR UPDATE");
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(account)
        .bind(&ack.intent)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(stale)?;
    let (data, hash) = snapshot(&row)?.ok_or_else(stale)?;
    if ack.fingerprint != hash {
        return Err(stale());
    }
    let task: String = sqlx::query_scalar(
        "INSERT INTO console_local_tasks(account,intent,snapshot)
         SELECT account,intent,$3 FROM console_local_offers
         WHERE account=$1 AND intent=$2 AND NOT revoked AND expires_at>clock_timestamp()
         ON CONFLICT(intent) DO NOTHING RETURNING task::text",
    )
    .bind(account)
    .bind(&ack.intent)
    .bind(data.to_string())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(stale)?;
    tx.commit().await?;
    Ok(json!({"task":task}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::AssertSqlSafe;

    #[tokio::test]
    async fn approval_is_scoped_exact_single_use_and_durable() {
        let database = crate::test_database::acquire();
        let db = PgPool::connect(&database.url).await.unwrap();
        let schema = format!(
            "d05_{:032x}",
            u128::from_be_bytes(crate::session::random().unwrap())
        );
        sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&db)
            .await
            .unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .after_connect(move |c, _| {
                let sql = format!("SET search_path TO {schema}");
                Box::pin(async move {
                    sqlx::query(AssertSqlSafe(sql)).execute(c).await?;
                    Ok(())
                })
            })
            .connect(&database.url)
            .await
            .unwrap();
        sqlx::raw_sql(SCHEMA).execute(&pool).await.unwrap();
        let intent = "a".repeat(32);
        sqlx::query("INSERT INTO console_local_offers VALUES($1,'alice','device-a','Desk','3060',$2,$3,$4,0,6000000000,5000000000,'test license',now()+interval '5 minutes',false)")
            .bind(&intent).bind(plan::MODEL).bind(plan::REVISION).bind(plan::FILES.map(|f|f.2).to_vec())
            .execute(&pool).await.unwrap();
        let view = list(&pool, "alice").await.unwrap();
        assert_eq!(plan::TOTAL, 3_154_468_385);
        assert_eq!(view["offers"][0]["upload"], false);
        assert_eq!(view["tasks"], json!([]));
        assert_eq!(list(&pool, "bob").await.unwrap()["offers"], json!([]));
        let ack = json!({"intent":intent,"confirmed":true,"fingerprint":view["offers"][0]["fingerprint"]});
        let body = serde_json::to_vec(&ack).unwrap();
        assert_eq!(confirm(&pool, "bob", &body).await.unwrap_err().status, 409);
        for (k, v) in [
            ("command", json!("bad")),
            ("confirmed", json!(false)),
            ("account", json!("alice")),
        ] {
            let mut changed = ack.clone();
            changed[k] = v;
            assert_eq!(
                confirm(&pool, "alice", changed.to_string().as_bytes())
                    .await
                    .unwrap_err()
                    .status,
                400
            );
        }
        for field in [
            "model='cloud'",
            "model='qwen3-4b-pilot:q8_0'",
            "file_hashes[1]='invalid'",
            "free_bytes=20",
            "cached=-1",
            "revoked=true",
            "expires_at=now()",
        ] {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query(AssertSqlSafe(format!(
                "UPDATE console_local_offers SET {field}"
            )))
            .execute(&mut *tx)
            .await
            .unwrap();
            let row = sqlx::query(AssertSqlSafe(SELECT))
                .bind("alice")
                .fetch_optional(&mut *tx)
                .await
                .unwrap();
            assert!(row.is_none_or(|row| snapshot(&row).unwrap().is_none()));
            tx.rollback().await.unwrap();
        }
        sqlx::query("UPDATE console_local_offers SET alias='Office'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            confirm(&pool, "alice", &body).await.unwrap_err().status,
            409
        );
        assert_eq!(list(&pool, "alice").await.unwrap()["tasks"], json!([]));
        sqlx::query("UPDATE console_local_offers SET alias='Desk'")
            .execute(&pool)
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            confirm(&pool, "alice", &body),
            confirm(&pool, "alice", &body)
        );
        assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
        assert_eq!(
            confirm(&pool, "alice", &body).await.unwrap_err().status,
            409
        );
        let refreshed = list(&pool, "alice").await.unwrap();
        assert_eq!(refreshed["offers"], json!([]));
        assert_eq!(refreshed["tasks"], json!(["1"]));
        assert_eq!(list(&pool, "bob").await.unwrap()["tasks"], json!([]));
    }
}
