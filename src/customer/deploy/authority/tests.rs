use super::super::{confirm, list};
use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request as Http,
};
use ring::signature::{Ed25519KeyPair, KeyPair};
mod fixture;
mod races;
mod receipts;
pub(super) use fixture::socket;

async fn call(state: &crate::State, key: &Ed25519KeyPair, action: &str, q: &Value) -> ApiResult {
    send(state, action, &signed(state, key, action, q)).await
}

fn signed(
    state: &crate::State,
    key: &Ed25519KeyPair,
    action: &str,
    q: &Value,
) -> (Vec<u8>, String) {
    let mut request = q.clone();
    let [a, b] = [(); 2].map(|()| u128::from_be_bytes(crate::session::random().unwrap()));
    request["nonce"] = json!(format!("{a:032x}{b:032x}"));
    if request.get("local_consent").is_none() {
        if matches!(action, "authorize" | "renew") {
            request["local_consent"] = json!("receive_only");
        } else if action == "activate" {
            request["local_consent"] = json!("publish_verified");
            let id = format!("{b:032x}{a:032x}");
            request["activation_id"] = json!(id);
            request["verified_receipt_digest"] = json!(receipts::verified(&request, &id));
        }
    }
    let bytes = request.to_string().into_bytes();
    let sig = key.sign(&message(&state.origin, action, &bytes));
    (bytes, URL_SAFE_NO_PAD.encode(sig))
}

async fn send(state: &crate::State, action: &str, wire: &(Vec<u8>, String)) -> ApiResult {
    let (parts, body) = Http::post(format!("/node/v1/resources/{action}"))
        .header("host", "localhost:9000")
        .header("content-type", "application/json")
        .header("x-burncloud-device-signature", &wire.1)
        .body(Body::from(wire.0.clone()))
        .unwrap()
        .into_parts();
    let reply = crate::entry::resource(state, &parts, body, action).await?;
    let raw = to_bytes(reply.into_body(), 32768).await.unwrap();
    if !matches!(action, "authorize" | "renew") {
        assert!(!raw.windows(11).any(|w| w == b"burncloud1_"));
    }
    Ok(serde_json::from_slice(&raw).unwrap())
}

fn key() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&crate::session::random::<32>().unwrap()).unwrap()
}

async fn confirmed(db: &PgPool, k: &Ed25519KeyPair, id: usize) -> i64 {
    let intent = format!("{id:032x}");
    sqlx::query(
        "INSERT INTO console_local_offers VALUES($1,'alice','device-a','Desk','3060',$2,$3,$4,0,6000000000,5000000000,'test license',now()+interval '2 hours',false)",
    )
    .bind(&intent)
    .bind(plan::MODEL)
    .bind(plan::REVISION)
    .bind(plan::FILES.map(|f| f.2).to_vec())
    .execute(db)
    .await
    .unwrap();
    let view = list(db, "alice").await.unwrap();
    let stale =
        json!({"intent":intent,"confirmed":true,"fingerprint":view["offers"][0]["fingerprint"]});
    sqlx::query(
        "UPDATE console_local_offers SET receive_approved=true,receive_key=$1,assignment_epoch=7,
 receive_seconds=$3,
 deployment_generation=(SELECT count(*) FROM console_local_offers),seed_roots=ARRAY['fixture:0','fixture:1'],
 seed_nodes=ARRAY[repeat('a',64),repeat('b',64)] WHERE intent=$2",
    )
    .bind(k.public_key().as_ref())
    .bind(&intent)
    .bind(if id == 10 { 60_i64 } else { 600 })
    .execute(db)
    .await
    .unwrap();
    assert_eq!(
        confirm(db, "alice", stale.to_string().as_bytes())
            .await
            .unwrap_err()
            .status,
        409
    );
    let view = list(db, "alice").await.unwrap();
    assert!(!view.to_string().contains("fixture:"));
    let ack =
        json!({"intent":intent,"confirmed":true,"fingerprint":view["offers"][0]["fingerprint"]});
    let result = confirm(db, "alice", ack.to_string().as_bytes())
        .await
        .unwrap();
    result["task"].as_str().unwrap().parse::<i64>().unwrap()
}

async fn task(db: &PgPool, k: &Ed25519KeyPair, id: usize) -> Value {
    let task = confirmed(db, k, id).await;
    let row = sqlx::query(LOCK).bind(task).fetch_one(db).await.unwrap();
    json!({"task":task,"binding":{"scope":scope(&row).unwrap(),"challenge":format!("{id:064x}")},
 "resources":resources(),"generation":0,"receive_only":true,"nonce":"f".repeat(64),
 "sent_ms":now(&mut db.acquire().await.unwrap()).await.unwrap()})
}

static SOURCE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn setup() -> (crate::State, crate::test_database::Database) {
    let (db, _, _slot, cluster) = crate::session::tests::isolated_pool().await;
    let state = crate::test_state(db.clone(), false);
    crate::session::migrate(
        &state,
        &URL_SAFE_NO_PAD.encode(crate::session::random::<32>().unwrap()),
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO console_accounts(account,username,role,salt,password_digest)
 VALUES('alice','alice','customer',repeat('s',32)::bytea,repeat('d',32)::bytea)",
    )
    .execute(&db)
    .await
    .unwrap();
    (state, cluster)
}

#[tokio::test]
async fn device_scope_three_resource_renewal_and_terminal_revoke() {
    let (state, cluster) = setup().await;
    let _guard = SOURCE.lock().await;
    let db = state.db.clone();
    let k = key();
    receipts::register(&db, &k).await;
    let mut q = task(&db, &k, 1).await;
    assert!(call(&state, &key(), "authorize", &q).await.is_err());
    for (field, v) in [
        ("/binding/scope/account", json!("bob")),
        ("/binding/scope/device", json!("other")),
        ("/binding/scope/assignment_epoch", json!(8)),
        ("/binding/scope/workload", json!("other")),
        ("/binding/scope/intent", json!("other")),
        ("/binding/scope/artifact_manifest", json!("other")),
        ("/resources/0/digest", json!("different")),
        ("/resources/1/bytes", json!(1)),
        ("/resources/0/legacy_only", json!(false)),
        ("/binding/scope/deployment_generation", json!(5)),
        ("/receive_only", json!(false)),
        ("/resources/2/source_version", json!("moving")),
        ("/sent_ms", json!(1)),
    ] {
        let mut bad = q.clone();
        *bad.pointer_mut(field).unwrap() = v;
        assert!(call(&state, &k, "authorize", &bad).await.is_err());
    }
    assert_eq!(fixture::count(), 0);
    let mut reordered = q.clone();
    reordered["resources"].as_array_mut().unwrap().swap(0, 1);
    assert!(call(&state, &k, "authorize", &reordered).await.is_err());
    let first = call(&state, &k, "authorize", &q).await.unwrap();
    assert_eq!(first["grant"]["links"].as_array().unwrap().len(), 3);
    assert_eq!(first["grant"]["resources"], q["resources"]);
    assert!(first["grant"]["previous"].is_null());
    assert!(call(&state, &k, "authorize", &q).await.is_err());
    q["generation"] = json!(1);
    let early = signed(&state, &k, "renew", &q);
    assert_eq!(send(&state, "renew", &early).await.err(), Some(conflict()));
    let mut replay = q.clone();
    replay["binding"]["challenge"] = json!("b".repeat(64));
    assert!(call(&state, &k, "activate", &replay).await.is_err());
    sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=1")
        .execute(&db)
        .await
        .unwrap();
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&db)
        .await
        .unwrap();
    let other = crate::session::tests::schema_pool(&cluster.url, schema).await;
    let restarted = crate::test_state(other, false);
    assert_eq!(
        send(&restarted, "renew", &early).await.err(),
        Some(denied())
    );
    restarted.db.close().await;
    assert!(call(&state, &k, "activate", &q).await.is_err());
    assert_eq!(send(&state, "renew", &early).await.err(), Some(denied()));
    let (a, b) = tokio::join!(call(&state, &k, "renew", &q), call(&state, &k, "renew", &q));
    assert_ne!(a.is_ok(), b.is_ok());
    let next = a.or(b).unwrap();
    assert_eq!(
        next["previous_status"],
        call(&state, &k, "status", &q).await.unwrap()["status"]
    );
    assert_eq!(next["grant"]["generation"], 2);
    assert_eq!(next["grant"]["previous"], 1);
    assert_ne!(
        hash(&first["grant"]["links"]),
        hash(&next["grant"]["links"])
    );
    assert_eq!(fixture::count(), 3);
    let revoke = signed(&state, &k, "revoke", &q);
    for _ in 0..2 {
        assert_eq!(
            send(&state, "revoke", &revoke).await.unwrap()["status"]["status"],
            "revoked"
        );
    }
    assert_eq!(fixture::count(), 0);
    q["generation"] = json!(2);
    assert_eq!(
        call(&state, &k, "status", &q).await.unwrap()["status"]["status"],
        "revoked"
    );
    for action in ["activate", "renew"] {
        assert!(call(&state, &k, action, &q).await.is_err());
    }
    publication(&state, &db, &k).await;
    offline(&state, &db, &k).await;
    limit(&state, &db, &k).await;
    changed_table(&state, &db, &k).await;
    races::check(&state, &db, &k).await;
    interrupted(&state, &db, &k).await;
}

async fn publication(state: &crate::State, db: &PgPool, k: &Ed25519KeyPair) {
    let mut other = task(db, k, 2).await;
    call(state, k, "authorize", &other).await.unwrap();
    other["generation"] = json!(1);
    fixture::clear();
    assert!(call(state, k, "activate", &other).await.is_err());
    assert_eq!(
        call(state, k, "status", &other).await.unwrap()["status"]["status"],
        "revoked"
    );
    let mut lost = task(db, k, 4).await;
    call(state, k, "authorize", &lost).await.unwrap();
    lost["generation"] = json!(1);
    fixture::clear();
    sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=$1")
        .bind(lost["task"].as_i64().unwrap())
        .execute(db)
        .await
        .unwrap();
    assert!(call(state, k, "renew", &lost).await.is_err());
    assert_eq!(fixture::count(), 0);
    let mut third = task(db, k, 3).await;
    call(state, k, "authorize", &third).await.unwrap();
    third["generation"] = json!(1);
    let (a, b) = tokio::join!(
        call(state, k, "activate", &third),
        call(state, k, "activate", &third)
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(a.or(b).unwrap()["publish"], true);
    call(state, k, "revoke", &third).await.unwrap();
    assert_eq!(fixture::count(), 0);
}

async fn browser(
    state: &crate::State,
    q: &Value,
    valid: bool,
    action: &str,
) -> Result<(), ApiError> {
    let session = URL_SAFE_NO_PAD.encode(crate::session::random::<32>().unwrap());
    sqlx::query("INSERT INTO console_sessions(account,token_hash) VALUES('alice',$1)")
        .bind(digest(&SHA256, session.as_bytes()).as_ref())
        .execute(&state.db)
        .await
        .unwrap();
    let (_, csrf) = crate::session::verify(state, &session, None, false)
        .await
        .unwrap();
    let (parts, body) = Http::post(format!("/node/v1/resources/{action}"))
        .header("host", "localhost:9000")
        .header("content-type", "application/json")
        .header("origin", &state.origin)
        .header("cookie", format!("__Host-bc_session={session}"))
        .header("x-console-csrf", if valid { &csrf } else { "invalid" })
        .body(Body::from(json!({"task":q["task"]}).to_string()))
        .unwrap()
        .into_parts();
    crate::entry::resource(state, &parts, body, action)
        .await
        .map(|_| ())
}

async fn offline(state: &crate::State, db: &PgPool, k: &Ed25519KeyPair) {
    use std::sync::atomic::Ordering;
    let mut q = task(db, k, 5).await;
    call(state, k, "authorize", &q).await.unwrap();
    q["generation"] = json!(1);
    let body = json!({"task":q["task"]}).to_string();
    assert!(retirement::cancel(db, "bob", body.as_bytes())
        .await
        .is_err());
    assert!(browser(state, &q, true, "authorize").await.is_err());
    assert!(browser(state, &q, false, "revoke").await.is_err());
    assert_eq!(fixture::count(), 3);
    fixture::OFFLINE.store(true, Ordering::Relaxed);
    assert_eq!(
        browser(state, &q, true, "revoke").await.unwrap_err().status,
        503
    );
    fixture::OFFLINE.store(false, Ordering::Relaxed);
    sqlx::query("UPDATE console_receive_assignments SET retry_at=clock_timestamp()")
        .execute(db)
        .await
        .unwrap();
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
    assert!(call(state, k, "activate", &q).await.is_err());
    browser(state, &q, true, "revoke").await.unwrap();
    let mut disabled = task(db, k, 6).await;
    call(state, k, "authorize", &disabled).await.unwrap();
    disabled["generation"] = json!(1);
    sqlx::raw_sql(
        "UPDATE console_accounts SET enabled=false WHERE account='alice';
 UPDATE console_accounts SET enabled=true WHERE account='alice';",
    )
    .execute(db)
    .await
    .unwrap();
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
    assert_eq!(
        call(state, k, "status", &disabled).await.unwrap()["status"]["status"],
        "revoked"
    );
    let older = task(db, k, 7).await;
    call(state, k, "authorize", &older).await.unwrap();
    let newer = task(db, k, 8).await;
    assert_eq!(
        call(state, k, "authorize", &newer).await.err(),
        Some(conflict())
    );
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
    call(state, k, "authorize", &newer).await.unwrap();
    sqlx::query("UPDATE console_local_offers SET revoked=true WHERE intent=$1")
        .bind(format!("{:032x}", 8))
        .execute(db)
        .await
        .unwrap();
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
}

async fn limit(state: &crate::State, db: &PgPool, k: &Ed25519KeyPair) {
    let mut q = task(db, k, 9).await;
    call(state, k, "authorize", &q).await.unwrap();
    for generation in 1..=32 {
        q["generation"] = json!(generation);
        sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=$1")
            .bind(q["task"].as_i64().unwrap())
            .execute(db)
            .await
            .unwrap();
        assert!(retirement::step(db).await.unwrap());
        let result = call(state, k, "renew", &q).await;
        if generation == 32 {
            assert_eq!(result.err(), Some(conflict()));
        } else {
            assert_eq!(result.unwrap()["grant"]["generation"], generation + 1);
        }
    }
    assert_eq!(fixture::count(), 0);
    let audit: String = sqlx::query_scalar(
        "SELECT string_agg(row_to_json(x)::text,',') FROM console_receive_events x",
    )
    .fetch_one(db)
    .await
    .unwrap();
    assert!(audit.contains("pending") && audit.contains("recovered") && audit.contains("expired"));
    assert!(
        !audit.contains("burncloud1_")
            && !audit.contains("fixture:")
            && !audit.contains("challenge")
    );
}

async fn changed_table(state: &crate::State, db: &PgPool, device: &Ed25519KeyPair) {
    use std::sync::atomic::Ordering;
    let mut request = task(db, device, 11).await;
    call(state, device, "authorize", &request).await.unwrap();
    request["generation"] = json!(1);
    sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=$1")
        .bind(request["task"].as_i64().unwrap())
        .execute(db)
        .await
        .unwrap();
    assert!(retirement::step(db).await.unwrap());
    fixture::OTHER_INDEX.store(true, Ordering::Relaxed);
    assert!(call(state, device, "renew", &request).await.is_err());
    fixture::OTHER_INDEX.store(false, Ordering::Relaxed);
    assert_eq!(fixture::count(), 0);
    assert_eq!(
        call(state, device, "status", &request).await.unwrap()["status"]["status"],
        "revoked"
    );
    assert!(call(state, device, "renew", &request).await.is_err());
}

#[tokio::test]
async fn wall_clock_expiry_hands_off_without_a_connected_receiver() {
    use std::time::Duration;
    let (state, _cluster) = setup().await;
    let _guard = SOURCE.lock().await;
    let db = &state.db;
    let device = key();
    receipts::register(db, &device).await;
    let mut request = task(db, &device, 10).await;
    let reply = call(&state, &device, "authorize", &request).await.unwrap();
    let until = reply["grant"]["expires_at_ms"].as_i64().unwrap();
    let remaining = until - reply["server_time_ms"].as_i64().unwrap();
    assert!((1..=55_000).contains(&remaining));
    let worker = tokio::spawn({
        let pool = db.clone();
        async move { retirement::monitor(&pool).await }
    });
    tokio::time::sleep(Duration::from_millis(remaining.cast_unsigned() + 500)).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while fixture::count() != 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    request["sent_ms"] = json!(now(&mut db.acquire().await.unwrap()).await.unwrap());
    request["generation"] = json!(1);
    let old = call(&state, &device, "status", &request).await.unwrap();
    assert_eq!(old["status"]["status"], "naturally_expired");
    let fresh = call(&state, &device, "renew", &request).await.unwrap();
    assert_eq!(fresh["grant"]["generation"], 2);
    assert_eq!(fresh["previous_status"], old["status"]);
    assert_eq!(fixture::count(), 3);
    call(&state, &device, "revoke", &request).await.unwrap();
    assert_eq!(fixture::count(), 0);
    worker.abort();
}

async fn queued(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(sum(cardinality(ids)),0) FROM console_receive_orphans")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn interrupted(state: &crate::State, db: &PgPool, device: &Ed25519KeyPair) {
    use std::sync::atomic::Ordering;
    let request = task(db, device, 23).await;
    fixture::FAIL_AFTER_ARCHIVES.store(true, Ordering::SeqCst);
    assert_eq!(
        call(state, device, "authorize", &request).await.err(),
        Some(unavailable())
    );
    assert_eq!(fixture::count(), 2);
    assert_eq!(queued(db).await, 2);
    let delivered: bool = sqlx::query_scalar(
        "SELECT generation>0 OR cardinality(ids)>0 FROM console_receive_assignments WHERE task=$1",
    )
    .bind(request["task"].as_i64().unwrap())
    .fetch_one(db)
    .await
    .unwrap();
    assert!(!delivered);
    assert!(!retirement::step(db).await.unwrap());
    assert_eq!(queued(db).await, 2);
    fixture::OFFLINE.store(false, Ordering::SeqCst);
    let next = task(db, device, 24).await;
    assert_eq!(
        call(state, device, "authorize", &next).await.err(),
        Some(conflict())
    );
    sqlx::query("UPDATE console_receive_orphans SET retry_at=clock_timestamp()")
        .execute(db)
        .await
        .unwrap();
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
    assert_eq!(queued(db).await, 0);
    call(state, device, "authorize", &next).await.unwrap();
    assert_eq!(queued(db).await, 0);
    assert!(!retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 3);
    call(state, device, "revoke", &next).await.unwrap();
    assert_eq!(fixture::count(), 0);
}
