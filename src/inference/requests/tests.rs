use super::*;
use crate::inference::{api, request_id, Endpoint};
use axum::body::{to_bytes, Bytes};
use serde_json::Value;

pub(in crate::inference) async fn schema(db: &PgPool) {
    sqlx::raw_sql("CREATE TEMP TABLE holds(account text,request text,state text,primary key(account,request));
        CREATE TEMP TABLE relay_console_usage(account text, request text,primary key(account,request));
        SET search_path TO pg_temp;").execute(db).await.unwrap();
    sqlx::raw_sql(SCHEMA).execute(db).await.unwrap();
}

async fn json_body(reply: Response) -> Value {
    let bytes = to_bytes(reply.into_body(), 4096).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(in crate::inference) async fn verify_replays(state: &crate::State, bearer: &str, id: &str) {
    for _ in 0..10 {
        let reply = api(
            state,
            Endpoint::Chat,
            Some(bearer),
            Some("opaque"),
            Bytes::from_static(br#"{"stream":true}"#),
        )
        .await
        .unwrap();
        assert_eq!(reply.status(), 409);
        assert_eq!(reply.headers()["x-request-id"], id);
        let status = json_body(reply).await;
        assert_eq!(status["error"]["code"], "request_already_submitted");
        assert!(status.get("choices").is_none());
    }
}

async fn open_pool(url: &str, schema: &str) -> PgPool {
    let schema = schema.to_owned();
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .after_connect(move |conn, _| {
            let name = schema.clone();
            Box::pin(async move {
                sqlx::query("SELECT set_config('search_path',$1,false)")
                    .bind(name)
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .unwrap()
}

#[tokio::test]
async fn concurrent_claims_and_fresh_database_connections_preserve_a_single_admission() {
    let database = crate::test_database::acquire();
    let schema = format!(
        "request_test_{:032x}",
        u128::from_be_bytes(crate::session::random().unwrap())
    );
    let db = open_pool(&database.url, &schema).await;
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE holds(account text, request text, state text,primary key(account,request));
        CREATE TABLE relay_console_usage(account text, request text,primary key(account,request));",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::raw_sql(SCHEMA).execute(&db).await.unwrap();
    let id = request_id("a", Some("opaque")).unwrap();
    let mut tasks = tokio::task::JoinSet::new();
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(11));
    for _ in 0..11 {
        let db = db.clone();
        let id = id.clone();
        let barrier = barrier.clone();
        tasks.spawn(async move {
            barrier.wait().await;
            claim(&db, "a", &id, b"private input")
                .await
                .unwrap()
                .is_none()
        });
    }
    let mut admissions = 0;
    while let Some(result) = tasks.join_next().await {
        admissions += u32::from(result.unwrap());
    }
    assert_eq!(admissions, 1);
    db.close().await;
    let db = open_pool(&database.url, &schema).await;
    sqlx::raw_sql(SCHEMA).execute(&db).await.unwrap();
    let saved: Vec<String> =
        sqlx::query_scalar("SELECT row_to_json(r)::text FROM console_chat_submissions r")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(saved.len(), 1);
    assert!(!saved[0].contains("private input") && !saved[0].contains("opaque"));
    let reply = claim(&db, "a", &id, b"private input")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(json_body(reply).await["status"], "pending_review");
    sqlx::query("INSERT INTO holds VALUES ('a',$1,'settled')")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO relay_console_usage VALUES ('a',$1)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    let settled = claim(&db, "a", &id, b"private input")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(json_body(settled).await["status"], "settled");
    db.close().await;
}

#[tokio::test]
async fn lookup_uses_only_account_local_wallet_evidence() {
    let database = crate::test_database::acquire();
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    schema(&db).await;
    let id = request_id("a", Some("opaque")).unwrap();
    let get = format!("/v1/requests/{id}");
    assert!(
        matches!(Endpoint::route(&axum::http::Method::GET,&get),Some(Endpoint::Status(value)) if value==id)
    );
    assert!(Endpoint::route(&axum::http::Method::GET, &format!("{get}/more")).is_none());
    assert!(claim(&db, "a", &id, b"request").await.unwrap().is_none());
    assert_eq!(status(&db, "b", &id).await.unwrap_err().status, 404);
    sqlx::query("INSERT INTO holds VALUES ('a',$1,'open'),('b',$1,'settled')")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO relay_console_usage VALUES ('b',$1)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    for (state, expected) in [
        ("open", "pending_review"),
        ("released", "released"),
        ("settled", "pending_review"),
    ] {
        sqlx::query("UPDATE holds SET state=$1 WHERE account='a'")
            .bind(state)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            json_body(status(&db, "a", &id).await.unwrap()).await["status"],
            expected
        );
    }
    sqlx::query("INSERT INTO relay_console_usage VALUES ('a',$1)")
        .bind(&id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        json_body(status(&db, "a", &id).await.unwrap()).await["status"],
        "settled"
    );
    assert!(claim(&db, "b", &id, b"request").await.unwrap().is_some());
}

#[tokio::test]
async fn disconnected_relay_never_causes_an_automatic_retry() {
    let database = crate::test_database::acquire();
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    schema(&db).await;
    let key = format!("{}.{}", "a".repeat(32), "b".repeat(64));
    let bearer = format!("Bearer {key}");
    sqlx::query("CREATE TEMP TABLE api_keys(key_id text,account text,status text,hash text)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO api_keys VALUES ($1,'a','active',encode($2,'hex'))")
        .bind(&key[..32])
        .bind(ring::digest::digest(&SHA256, key.as_bytes()).as_ref())
        .execute(&db)
        .await
        .unwrap();
    let state = crate::test_state(db.clone(), false);
    let body =
        Bytes::from_static(br#"{"model":"m","messages":[{"role":"user","content":"private"}]}"#);
    let reply = api(
        &state,
        Endpoint::Chat,
        Some(&bearer),
        Some("opaque"),
        body.clone(),
    )
    .await
    .unwrap();
    assert_eq!(reply.status(), 502);
    let id = request_id("a", Some("opaque")).unwrap();
    assert_eq!(reply.headers()["x-request-id"], id);
    drop(state);
    let fresh = crate::test_state(db, false);
    let retry = api(&fresh, Endpoint::Chat, Some(&bearer), Some("opaque"), body)
        .await
        .unwrap();
    assert_eq!(retry.status(), 409);
    assert_eq!(retry.headers()["location"], format!("/v1/requests/{id}"));
    let record = json_body(retry).await;
    assert_eq!(record["status"], "pending_review");
    assert_eq!(record["error"]["code"], "request_already_submitted");
    let lookup = api(
        &fresh,
        Endpoint::Status(&id),
        Some(&bearer),
        None,
        Bytes::new(),
    )
    .await
    .unwrap();
    assert_eq!(json_body(lookup).await["status"], "pending_review");
    let changed = api(
        &fresh,
        Endpoint::Chat,
        Some(&bearer),
        Some("opaque"),
        Bytes::from_static(b"{}"),
    )
    .await
    .unwrap();
    assert_eq!(
        json_body(changed).await["error"]["code"],
        "idempotency_conflict"
    );
}
