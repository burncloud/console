use super::super::{confirm, list};
use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request as Http,
};
use ring::signature::{Ed25519KeyPair, KeyPair};
mod fixture;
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

async fn task(db: &PgPool, k: &Ed25519KeyPair, id: usize) -> Value {
    let intent = format!("{id:032x}");
    sqlx::query("INSERT INTO console_local_offers VALUES($1,'alice','device-a','Desk','3060',$2,$3,$4,0,6000000000,5000000000,'test license',now()+interval '2 hours',false)")
 .bind(&intent).bind(plan::MODEL).bind(plan::REVISION).bind(plan::FILES.map(|f|f.2).to_vec()).execute(db).await.unwrap();
    let view = list(db, "alice").await.unwrap();
    let ack =
        json!({"intent":intent,"confirmed":true,"fingerprint":view["offers"][0]["fingerprint"]});
    let result = confirm(db, "alice", ack.to_string().as_bytes())
        .await
        .unwrap();
    let task = result["task"].as_str().unwrap().parse::<i64>().unwrap();
    sqlx::query("INSERT INTO console_receive_assignments(task,device_key,epoch,deployment,roots,nodes,approved)
 VALUES($1,$2,7,4,ARRAY['fixture:0','fixture:1'],ARRAY[repeat('a',64),repeat('b',64)],true)")
 .bind(task).bind(k.public_key().as_ref()).execute(db).await.unwrap();
    let row = sqlx::query(LOCK).bind(task).fetch_one(db).await.unwrap();
    json!({"task":task,"binding":{"scope":scope(&row).unwrap(),"challenge":format!("{id:064x}")},
 "resources":resources(),"generation":0,"receive_only":true,"nonce":"f".repeat(64),
 "sent_ms":now(&mut db.acquire().await.unwrap()).await.unwrap()})
}

#[tokio::test]
async fn device_scope_three_resource_renewal_and_terminal_revoke() {
    let (db, _, _slot, _cluster) = crate::session::tests::isolated_pool().await;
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
    let k = key();
    let mut q = task(&db, &k, 1).await;
    assert!(call(&state, &key(), "authorize", &q).await.is_err());
    for (field, v) in [
        ("/binding/scope/account", json!("bob")),
        ("/binding/scope/device", json!("other")),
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
    publication(state, db, k).await;
}

async fn publication(state: crate::State, db: PgPool, k: Ed25519KeyPair) {
    let mut other = task(&db, &k, 2).await;
    call(&state, &k, "authorize", &other).await.unwrap();
    other["generation"] = json!(1);
    fixture::clear();
    assert!(call(&state, &k, "activate", &other).await.is_err());
    assert_eq!(
        call(&state, &k, "status", &other).await.unwrap()["status"]["status"],
        "revoked"
    );
    let mut lost = task(&db, &k, 4).await;
    call(&state, &k, "authorize", &lost).await.unwrap();
    lost["generation"] = json!(1);
    fixture::clear();
    sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=$1")
        .bind(lost["task"].as_i64().unwrap())
        .execute(&db)
        .await
        .unwrap();
    assert!(call(&state, &k, "renew", &lost).await.is_err());
    assert_eq!(fixture::count(), 0);
    let mut third = task(&db, &k, 3).await;
    call(&state, &k, "authorize", &third).await.unwrap();
    third["generation"] = json!(1);
    let (a, b) = tokio::join!(
        call(&state, &k, "activate", &third),
        call(&state, &k, "activate", &third)
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(a.or(b).unwrap()["publish"], true);
    call(&state, &k, "revoke", &third).await.unwrap();
    assert_eq!(fixture::count(), 0);
}
