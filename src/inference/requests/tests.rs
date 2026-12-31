use super::*;
use crate::inference::{api, request_id, Endpoint};
use axum::body::{to_bytes, Bytes};
use serde_json::Value;

pub(in crate::inference) async fn schema(db: &PgPool) {
    sqlx::raw_sql("CREATE TEMP TABLE holds(account text,request text,state text,created_at bigint,primary key(account,request));
        CREATE TEMP TABLE relay_console_usage(account text, request text,primary key(account,request));
        CREATE TEMP TABLE router_disabled_accounts(account text PRIMARY KEY);
        SET search_path TO pg_temp;").execute(db).await.unwrap();
    sqlx::raw_sql(crate::ops::admission::SCHEMA)
        .execute(db)
        .await
        .unwrap();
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
        "CREATE TABLE holds(account text, request text, state text,created_at bigint,primary key(account,request));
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
    let first = json_body(reply).await;
    assert_eq!(first["review_overdue"], false);
    assert!(first["review_deadline_unix_ms"].as_i64().unwrap() > 0);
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
    assert_eq!(
        record["review_deadline_unix_ms"],
        first["review_deadline_unix_ms"]
    );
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

fn reply(http: u16) -> Response {
    Response::builder()
        .status(http)
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn only_pre_dispatch_rejections_resolve_without_a_hold() {
    let database = crate::test_database::acquire();
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    schema(&db).await;
    for http in [
        200, 399, 400, 401, 402, 403, 404, 405, 408, 409, 428, 429, 430, 502, 503,
    ] {
        let id = request_id("a", Some(&http.to_string())).unwrap();
        let expected = if [400, 401, 402, 403, 404, 429].contains(&http) {
            "rejected"
        } else {
            "pending_review"
        };
        assert!(claim(&db, "a", &id, b"original").await.unwrap().is_none());
        assert!(claim(&db, "b", &id, b"other").await.unwrap().is_none());
        let actual = received(&db, "a", &id, reply(http)).await.unwrap();
        assert_eq!(actual.status(), http);
        assert_eq!(read(&db, "a", &id).await.unwrap().status, expected);
        assert_eq!(read(&db, "b", &id).await.unwrap().status, "pending_review");
        let retry = claim(&db, "a", &id, b"original").await.unwrap().unwrap();
        assert_eq!(retry.status(), 409);
        assert_eq!(json_body(retry).await["status"], expected);
        let changed = claim(&db, "a", &id, b"changed").await.unwrap().unwrap();
        assert_eq!(
            json_body(changed).await["error"]["code"],
            "idempotency_conflict"
        );
    }
    db.close().await;
    let id = request_id("a", Some("failed-write")).unwrap();
    let unresolved = received(&db, "a", &id, reply(400)).await.unwrap();
    assert_eq!(unresolved.status(), 503);
    assert_eq!(unresolved.headers()["x-request-id"], id);
    assert_eq!(json_body(unresolved).await["status"], "pending_review");
    for http in [200, 409, 500] {
        assert_eq!(
            received(&db, "a", &id, reply(http)).await.unwrap().status(),
            http
        );
    }
}

#[tokio::test]
async fn wallet_and_usage_evidence_override_an_earlier_rejection_after_migration() {
    let database = crate::test_database::acquire();
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TEMP TABLE console_chat_submissions(
        account text, request text, body_digest bytea, submitted_at timestamptz default now(),
        PRIMARY KEY(account,request));
        INSERT INTO console_chat_submissions(account, request, body_digest)
         VALUES ('a','old', decode(repeat('00',32),'hex'));",
    )
    .execute(&db)
    .await
    .unwrap();
    schema(&db).await;
    assert_eq!(
        read(&db, "a", "old").await.unwrap().status,
        "pending_review"
    );
    received(&db, "a", "old", reply(403)).await.unwrap();
    sqlx::raw_sql(SCHEMA).execute(&db).await.unwrap();
    assert_eq!(read(&db, "a", "old").await.unwrap().status, "rejected");
    sqlx::query("INSERT INTO relay_console_usage VALUES ('a','old')")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        read(&db, "a", "old").await.unwrap().status,
        "pending_review"
    );
    sqlx::query("INSERT INTO holds VALUES ('a','old','open')")
        .execute(&db)
        .await
        .unwrap();
    for (state, expected) in [
        ("open", "pending_review"),
        ("released", "released"),
        ("settled", "settled"),
    ] {
        sqlx::query("UPDATE holds SET state=$1 WHERE request='old'")
            .bind(state)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(read(&db, "a", "old").await.unwrap().status, expected);
    }
}

#[tokio::test]
async fn gateway_rejection_is_queryable_and_replay_cannot_call_the_gateway() {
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut state = crate::test_state(db.clone(), false);
    state.port = listener.local_addr().unwrap().port();
    let body = Bytes::from_static(br#"{"model":"unavailable"}"#);
    let id = request_id("a", Some("opaque")).unwrap();
    let relay = async {
        let (socket, _) = listener.accept().await.unwrap();
        let handler =
            hyper::service::service_fn(|req: hyper::Request<hyper::body::Incoming>| async {
                assert_eq!(req.headers()["idempotency-key"], id);
                let _ = to_bytes(Body::new(req.into_body()), 256).await.unwrap();
                Ok::<_, std::convert::Infallible>(reply(404))
            });
        hyper::server::conn::http1::Builder::new()
            .serve_connection(hyper_util::rt::TokioIo::new(socket), handler)
            .await
            .unwrap();
    };
    let call = api(
        &state,
        Endpoint::Chat,
        Some(&bearer),
        Some("opaque"),
        body.clone(),
    );
    let ((), result) = tokio::join!(relay, call);
    let result = result.unwrap();
    assert_eq!(result.status(), 404);
    assert_eq!(result.headers()["x-request-id"], id);
    let fresh = crate::test_state(db, false);
    let retry = api(&fresh, Endpoint::Chat, Some(&bearer), Some("opaque"), body)
        .await
        .unwrap();
    assert_eq!(retry.status(), 409);
    assert_eq!(json_body(retry).await["status"], "rejected");
    let lookup = api(
        &fresh,
        Endpoint::Status(&id),
        Some(&bearer),
        None,
        Bytes::new(),
    )
    .await
    .unwrap();
    assert_eq!(json_body(lookup).await["status"], "rejected");
}

#[tokio::test]
async fn a_review_window_never_restarts_or_changes_the_billing_outcome() {
    let database = crate::test_database::acquire();
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    schema(&db).await;
    let id = request_id("customer", Some("review")).unwrap();
    assert!(claim(&db, "customer", &id, b"body")
        .await
        .unwrap()
        .is_none());
    sqlx::query("UPDATE console_chat_submissions SET submitted_at=to_timestamp(1000.555)")
        .execute(&db)
        .await
        .unwrap();
    let old = json_body(status(&db, "customer", &id).await.unwrap()).await;
    assert_eq!(old["review_deadline_unix_ms"], 87_400_555);
    assert_eq!(old["review_overdue"], true);
    assert_eq!(old["status"], "pending_review");
    sqlx::query(
        "INSERT INTO holds VALUES('customer',$1,'open',1000556),('other',$1,'open',1000554)",
    )
    .bind(&id)
    .execute(&db)
    .await
    .unwrap();
    for (account, deadline) in [("customer", 87_400_555), ("other", 87_400_554)] {
        let saved = json_body(status(&db, account, &id).await.unwrap()).await;
        assert_eq!(saved["review_deadline_unix_ms"], deadline);
        let again = json_body(claim(&db, account, &id, b"body").await.unwrap().unwrap()).await;
        assert_eq!(again["review_deadline_unix_ms"], deadline);
        assert_eq!(again["status"], "pending_review");
    }
    sqlx::query("UPDATE holds SET state='released' WHERE account='customer'")
        .execute(&db)
        .await
        .unwrap();
    let closed = json_body(status(&db, "customer", &id).await.unwrap()).await;
    assert_eq!(closed["status"], "released");
    assert!(closed.get("review_deadline_unix_ms").is_none());
    assert!(closed.get("review_overdue").is_none());
}
