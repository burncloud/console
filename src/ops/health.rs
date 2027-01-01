//! Live dependency checks and seven-day sample history. Stopped processes and failures
//! to persist to the primary database leave gaps. Never backfill missing observations.
use super::{ApiError, State};
use serde_json::json;
use sqlx::PgPool;
use std::sync::{Arc, Weak};
use tokio::time::{interval, timeout, Duration, MissedTickBehavior};

const PERIOD: Duration = Duration::from_secs(30);
#[derive(Default)]
pub(crate) struct Readiness(std::sync::Mutex<Option<std::time::Instant>>);
impl Readiness {
    pub(crate) fn ready(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|sample| sample.is_some_and(|t| t.elapsed() < PERIOD * 3))
    }
    fn record(&self, report: &serde_json::Value, has_offer: bool) {
        let usable = has_offer
            && ["wallet", "identity", "relay"]
                .iter()
                .all(|name| report[*name] == true)
            && ["catalog", "ledger"]
                .iter()
                .all(|name| report["dependencies"][*name]["database"] == true);
        if let Ok(mut sample) = self.0.lock() {
            *sample = usable.then(std::time::Instant::now);
        }
    }
}

const DB_BUDGET: Duration = Duration::from_secs(5);
pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS console_health_history (
        id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
        at BIGINT NOT NULL CHECK (at>=0),
        wallet BOOLEAN NOT NULL,
        identity BOOLEAN NOT NULL,
        relay BOOLEAN NOT NULL
    );
    ALTER TABLE console_health_history ADD COLUMN IF NOT EXISTS dependencies JSONB;
    CREATE INDEX IF NOT EXISTS console_health_recent ON console_health_history(at DESC,id DESC);
";
const INSERT: &str = "
    WITH sample AS (SELECT floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint as ms),
    raised AS (INSERT INTO console_ops_alerts(source,opened_at)
        SELECT 'dependencies',ms FROM sample WHERE NOT $5 ON CONFLICT DO NOTHING),
    recovered AS (UPDATE console_ops_alerts SET closed_at=(SELECT ms FROM sample)
        WHERE $5 AND source='dependencies' AND closed_at IS NULL),
    expired AS (DELETE FROM console_health_history WHERE at < (SELECT ms FROM sample)-604800000)
    INSERT INTO console_health_history(at,wallet,identity,relay,dependencies)
    SELECT ms,$1,$2,$3,$4::jsonb FROM sample";
pub(super) const HISTORY: &str = "
    SELECT row_to_json(t)::text FROM (
        SELECT at,wallet,identity,relay,dependencies FROM console_health_history
        WHERE at BETWEEN floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint-604800000
                     AND floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint
        ORDER BY at DESC,id DESC LIMIT 51 OFFSET $1
    ) t";

async fn readable(db: &PgPool, statement: &'static str) -> bool {
    matches!(
        timeout(DB_BUDGET, sqlx::query(statement).execute(db)).await,
        Ok(Ok(_))
    )
}

pub(super) async fn observe(state: &State) -> serde_json::Value {
    let (wallet, identity, response, ledger, catalog, primary_up, identity_up, relay_up) = tokio::join!(
        readable(&state.db, "SELECT 1 FROM balances LIMIT 1"),
        readable(&state.identity, "SELECT 1 FROM api_keys LIMIT 1"),
        state.admin("price-reviews", json!({})),
        readable(&state.db, "SELECT 1 FROM entries LIMIT 1"),
        readable(&state.db, "SELECT 1 FROM catalog LIMIT 1"),
        readable(&state.db, "SELECT 1"),
        readable(&state.identity, "SELECT 1"),
        state.relay_alive(),
    );
    let reviews = response.is_ok_and(|data| data["items"].is_array());
    let relay = relay_up && reviews;

    let dependencies = json!({
        "wallet":{"alive":primary_up,"database":wallet}, "identity":{"alive":identity_up,"database":identity},
        "ledger":{"alive":primary_up,"database":ledger}, "catalog":{"alive":primary_up,"database":catalog},
        "relay":{"alive":relay_up,"price_reviews":reviews}
    });
    let write = sqlx::query(INSERT)
        .bind(wallet)
        .bind(identity)
        .bind(relay)
        .bind(dependencies.to_string())
        .bind(wallet && identity && relay && ledger && catalog)
        .execute(&state.db);
    if !matches!(timeout(DB_BUDGET,write).await, Ok(Ok(result)) if result.rows_affected()==1) {
        eprintln!("Health sample was not persisted. The observation timeline has a gap.");
    }
    json!({"wallet":wallet,"identity":identity,"relay":relay,"dependencies":dependencies})
}

async fn poll(state: Weak<State>) {
    let mut ticks = interval(PERIOD);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let Some(current) = state.upgrade() else {
            break;
        };
        let (report, offers) = tokio::join!(
            observe(&current),
            timeout(DB_BUDGET, crate::customer::public_catalog(&current.db))
        );
        let priced = matches!(offers, Ok(Ok(ref data)) if data["prices"].as_array().is_some_and(|v|!v.is_empty()));
        current.readiness.record(&report, priced);
    }
}

pub(crate) async fn start_monitor(state: &Arc<State>) -> Result<(), ApiError> {
    if !state.ops {
        return Err(ApiError::new(403, "forbidden"));
    }
    sqlx::raw_sql(super::admission::SCHEMA)
        .execute(&state.db)
        .await?;
    sqlx::raw_sql(SCHEMA).execute(&state.db).await?;
    tokio::spawn(poll(Arc::downgrade(state)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{isolated_pool, query::read};

    #[test]
    fn readiness_requires_recent_complete_dependency_and_offer_evidence() {
        let probe = Readiness::default();
        let ok = json!({"identity":true,"wallet":true,"relay":true,
            "dependencies":{"catalog":{"database":true},"ledger":{"database":true}}});
        assert!(!probe.ready());
        probe.record(&ok, false);
        assert!(!probe.ready());
        probe.record(&ok, true);
        assert!(probe.ready());
        *probe.0.lock().unwrap() = std::time::Instant::now().checked_sub(PERIOD * 4);
        assert!(!probe.ready());
        probe.record(&ok, true);
        probe.record(&json!({"relay":true}), true);
        assert!(!probe.ready());
        for k in ["wallet", "relay", "identity"] {
            let mut report = ok.clone();
            report[k] = json!(false);
            probe.record(&report, true);
            assert!(!probe.ready());
        }
    }

    #[tokio::test]
    async fn monitor_records_initial_probe_and_manual_recovery_without_credentials() {
        let (db, _database) = isolated_pool().await;
        let customer = Arc::new(crate::test_state(db.clone(), false));
        assert_eq!(
            start_monitor(&customer).await,
            Err(ApiError::new(403, "forbidden"))
        );
        sqlx::query("CREATE TEMP TABLE balances(id int)")
            .execute(&db)
            .await
            .unwrap();
        let state = Arc::new(crate::test_state(db.clone(), true));
        start_monitor(&state).await.unwrap();
        let first = timeout(Duration::from_secs(5), async {
            loop {
                let page = read(&state, "/health/history", "").await.unwrap();
                if page["history"][0]["at"].is_i64() {
                    break page["history"][0].clone();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(first["at"].as_i64().unwrap() > 0);
        assert_eq!(first["wallet"], true);
        assert_eq!(first["identity"], false);
        assert_eq!(first["relay"], false);
        for name in ["wallet", "ledger", "identity", "catalog"] {
            assert_eq!(first["dependencies"][name]["alive"], true);
            assert_eq!(first["dependencies"][name]["database"], name == "wallet");
        }
        assert_eq!(
            first["dependencies"]["relay"],
            json!({"alive":false,"price_reviews":false})
        );
        sqlx::query("CREATE TEMP TABLE api_keys(id int)")
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("CREATE TEMP TABLE entries(id int)")
            .execute(&db)
            .await
            .unwrap();
        let current = read(&state, "/health", "").await.unwrap();
        assert_eq!(current["dependencies"]["ledger"]["database"], true);
        assert_eq!(current["dependencies"]["catalog"]["database"], false);
        assert_eq!(current["dependencies"]["identity"]["database"], true);
        assert_eq!(current["relay"], false);
        let page = read(&state, "/health/history", "page=0").await.unwrap();
        assert_eq!(page["history"][0]["identity"], true);
        assert_eq!(page["history"][0]["dependencies"], current["dependencies"]);
        sqlx::raw_sql("DROP TABLE entries; CREATE TEMP TABLE catalog(id int)")
            .execute(&db)
            .await
            .unwrap();
        let changed = observe(&state).await;
        assert_eq!(changed["dependencies"]["ledger"]["database"], false);
        assert_eq!(changed["dependencies"]["catalog"]["database"], true);
        assert_eq!(changed["dependencies"]["wallet"]["database"], true);
        assert_eq!(page["history"][1], first);
        assert_eq!(page["more"], false);
        assert!(read(&state, "/health/history", "page=-1").await.is_err());
        assert!(read(&state, "/health/history", "page=0&page=1")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn seven_day_history_pages_in_reverse_id_order_and_prunes_expired_rows() {
        let (db, _database) = isolated_pool().await;
        let state = crate::test_state(db.clone(), true);
        sqlx::raw_sql(crate::ops::admission::SCHEMA)
            .execute(&db)
            .await
            .unwrap();
        sqlx::raw_sql(SCHEMA).execute(&db).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO console_health_history(at,wallet,identity,relay) VALUES
            (1,true,true,true),(9223372036854775807,true,true,true);
            INSERT INTO console_health_history(at,wallet,identity,relay)
            SELECT floor(EXTRACT(epoch FROM statement_timestamp())*1000)::bigint-1000,n=1,true,false
              FROM generate_series(1,51) n ORDER BY n;",
        )
        .execute(&db)
        .await
        .unwrap();
        let first = read(&state, "/health/history", "").await.unwrap();
        let second = read(&state, "/health/history", "page=1").await.unwrap();
        assert_eq!(first["history"].as_array().unwrap().len(), 50);
        assert_eq!(first["more"], true);
        assert_eq!(first["history"][49]["wallet"], false);
        assert_eq!(second["history"].as_array().unwrap().len(), 1);
        assert_eq!(second["more"], false);
        assert_eq!(second["history"][0]["wallet"], true);
        assert!(second["history"][0]["dependencies"].is_null());
        let current = observe(&state).await;
        for k in ["wallet", "identity", "relay"] {
            assert_eq!(current[k], false);
        }
        let expired: i64 =
            sqlx::query_scalar("SELECT count(*) FROM console_health_history WHERE at=1")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(expired, 0);
    }
}
