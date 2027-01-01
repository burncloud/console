use super::*;
use std::{sync::Mutex, time::Duration};
use tokio::sync::Notify;

static ACTION: Mutex<Option<&str>> = Mutex::new(None);
static ARRIVED: Notify = Notify::const_new();
static RESUME: Notify = Notify::const_new();

pub(super) async fn pause(action: &Value) {
    let paused = ACTION.lock().unwrap().take_if(|name| action == *name);
    if paused.is_some() {
        ARRIVED.notify_one();
        RESUME.notified().await;
    }
}

pub(super) async fn check(state: &crate::State, db: &PgPool, key: &Ed25519KeyPair) {
    tokio::time::timeout(Duration::from_secs(5), sequence(state, db, key))
        .await
        .unwrap();
}

async fn sequence(state: &crate::State, db: &PgPool, key: &Ed25519KeyPair) {
    let mut request = task(db, key, 20).await;
    call(state, key, "authorize", &request).await.unwrap();
    request["generation"] = json!(1);
    let until: i64 = sqlx::query_scalar(
        "UPDATE console_receive_assignments SET until_ms=console_now_ms()+400
         WHERE task=$1 RETURNING until_ms",
    )
    .bind(request["task"].as_i64().unwrap())
    .fetch_one(db)
    .await
    .unwrap();
    *ACTION.lock().unwrap() = Some("status");
    let cross_deadline = async {
        ARRIVED.notified().await;
        let mut clock = db.acquire().await.unwrap();
        let mut at = now(&mut clock).await.unwrap();
        assert!(at < until);
        while at < until {
            tokio::time::sleep(Duration::from_millis(until.abs_diff(at))).await;
            at = now(&mut clock).await.unwrap();
        }
        RESUME.notify_one();
    };
    let (old, ()) = tokio::join!(call(state, key, "status", &request), cross_deadline);
    assert_eq!(old.unwrap()["status"]["status"], "naturally_expired");
    assert_eq!(fixture::count(), 0);

    *ACTION.lock().unwrap() = Some("issue");
    let revoke = async {
        ARRIVED.notified().await;
        let wait_for_lock = async {
            while !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM pg_locks
                 WHERE relation='console_receive_assignments'::regclass
                 AND cardinality(pg_blocking_pids(pid))>0)",
            )
            .fetch_one(db)
            .await
            .unwrap()
            {
                tokio::task::yield_now().await;
            }
            RESUME.notify_one();
        };
        let (result, ()) = tokio::join!(call(state, key, "revoke", &request), wait_for_lock);
        assert_eq!(result.unwrap()["status"]["status"], "revoked");
    };
    let (renewed, ()) = tokio::join!(call(state, key, "renew", &request), revoke);
    assert_eq!(renewed.unwrap()["grant"]["generation"], 2);
    request["generation"] = json!(2);
    let latest = call(state, key, "status", &request).await.unwrap();
    assert_eq!(latest["status"]["status"], "revoked");
    assert_eq!(fixture::count(), 0);
    assert!(call(state, key, "renew", &request).await.is_err());

    let old = task(db, key, 21).await;
    call(state, key, "authorize", &old).await.unwrap();
    let next = task(db, key, 22).await;
    *ACTION.lock().unwrap() = Some("revoke");
    let authorize = async {
        ARRIVED.notified().await;
        let result = call(state, key, "authorize", &next).await;
        assert_eq!(result.err(), Some(conflict()));
        assert_eq!(fixture::count(), 3);
        RESUME.notify_one();
    };
    let (retired, ()) = tokio::join!(retirement::step(db), authorize);
    assert!(retired.unwrap());
    assert_eq!(fixture::count(), 0);
    call(state, key, "authorize", &next).await.unwrap();
    assert_eq!(fixture::count(), 3);
    call(state, key, "revoke", &next).await.unwrap();
    assert_eq!(fixture::count(), 0);
}
