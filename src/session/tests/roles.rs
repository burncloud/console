//! Exercise the real HTTP entry point, cookie realms and persisted grants without a network listener.
use super::{digest, isolated_pool, json, migrate, remove_schema, secret, PgPool, State, SHA256};
use crate::{access, bridge, entry, session, test_database::TRACE_FIXTURE, test_state};
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use hyper_util::rt::TokioIo;
use serde_json::Value;

#[derive(Default)]
struct Client {
    cookie: String,
    csrf: String,
    key: String,
    idempotency: Option<&'static str>,
    account: String,
}

impl Client {
    async fn send(
        &self,
        state: &State,
        uri: &str,
        input: Option<&Value>,
        status: u16,
    ) -> (String, Value) {
        let (browser, server) = tokio::io::duplex(8192);
        let handler = hyper::service::service_fn(|request| async {
            Ok::<_, std::convert::Infallible>(entry::handle(state, request).await)
        });
        let listener = hyper::server::conn::http1::Builder::new();
        let serve = listener.serve_connection(TokioIo::new(server), handler);
        let call = async {
            let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(browser))
                .await
                .unwrap();
            tokio::spawn(conn);
            let mut request = Request::builder()
                .uri(uri)
                .header("connection", "close")
                .header("host", state.origin.trim_start_matches("https://"))
                .header("origin", &state.origin);
            if !self.cookie.is_empty() {
                request = request.header("cookie", &self.cookie);
            }
            if !self.key.is_empty() && uri.starts_with("/v1/") {
                request = request.header("authorization", format!("Bearer {}", self.key));
            }
            if input.is_some() {
                request = request
                    .method("POST")
                    .header("content-type", "application/json")
                    .header("x-console-csrf", &self.csrf);
                if uri == "/v1/chat/completions" {
                    if let Some(id) = self.idempotency {
                        request = request.header("idempotency-key", id);
                    }
                }
            }
            let reply = sender
                .send_request(
                    request
                        .body(Body::from(input.map_or_default(ToString::to_string)))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(reply.headers()["cache-control"], "no-store");
            let cookie = reply
                .headers()
                .get("set-cookie")
                .map_or("", |v| v.to_str().unwrap())
                .to_owned();
            let actual = reply.status();
            let body = to_bytes(Body::new(reply.into_body()), 1 << 18)
                .await
                .unwrap();
            let value = serde_json::from_slice::<Value>(&body).unwrap();
            assert_eq!(actual, status, "{uri} error={}", value["error"]);
            (cookie, value)
        };
        let (result, reply) = tokio::join!(serve, call);
        result.unwrap();
        reply
    }
    async fn get(&self, state: &State, uri: &str, status: u16) -> Value {
        self.send(state, uri, None, status).await.1
    }
    async fn post(&self, state: &State, uri: &str, body: Value, status: u16) -> Value {
        self.send(state, uri, Some(&body), status).await.1
    }
    async fn login(state: &State, user: &str, password: &str, status: u16) -> Self {
        let anonymous = Self {
            csrf: "login".into(),
            ..Self::default()
        };
        let uri = if state.ops {
            "/ops/v1/session"
        } else {
            "/console/v1/session"
        };
        let form = json!({"username":user,"password":password});
        let (header, body) = anonymous.send(state, uri, Some(&form), status).await;
        if status != 200 {
            assert_eq!(header.len(), 0);
            assert_eq!(body, json!({"error":"invalid_credentials"}));
            return anonymous;
        }
        let (cookie, attrs) = header.split_once(';').unwrap();
        assert!(cookie.starts_with(if state.ops {
            "__Host-bc_ops="
        } else {
            "__Host-bc_session="
        }));
        assert!(attrs.contains("Secure; HttpOnly; SameSite=Strict"));
        let session = Self {
            cookie: cookie.to_owned(),
            csrf: body["csrf"].as_str().unwrap().into(),
            account: body["account"].as_str().unwrap().into(),
            key: String::new(),
            idempotency: Some("fixture"),
        };
        assert_eq!(session.get(state, uri, 200).await, body);
        session
    }
}

async fn customer(site: &State, user: &str, letter: &str, amount: i64) -> Client {
    let password = secret();
    let salt = session::random().unwrap();
    let hash = session::derive(password.clone(), salt).await.unwrap();
    let id = letter.repeat(32);
    let account = format!("u_{id}");
    sqlx::query(
        "INSERT INTO console_accounts(account,username,role,salt,password_digest)
        VALUES ($1,$2,'customer',$3,$4)",
    )
    .bind(&account)
    .bind(user)
    .bind(salt.as_slice())
    .bind(hash.as_slice())
    .execute(&site.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO balances VALUES ($1,'usd',$2,0,$2)")
        .bind(&account)
        .bind(amount)
        .execute(&site.db)
        .await
        .unwrap();
    let key = format!("{id}.{}", "c".repeat(64));
    sqlx::query("INSERT INTO api_keys VALUES ($1,$2,'active',encode($3,'hex'),left($1,8),1)")
        .bind(&id)
        .bind(&account)
        .bind(digest(&SHA256, key.as_bytes()).as_ref())
        .execute(&site.db)
        .await
        .unwrap();
    let mut session = Client::login(site, user, &password, 200).await;
    assert_eq!(session.account, account);
    assert_eq!(
        session.get(site, "/console/v1/balance", 200).await["available"],
        amount.to_string()
    );
    let keys = session.get(site, "/console/v1/keys", 200).await;
    assert_eq!(keys["keys"].as_array().unwrap().len(), 1);
    assert_eq!(keys["keys"][0]["key_id"], id);
    assert!(!keys.to_string().contains(&key));
    session.key = key;
    session
}

async fn setup(db: &PgPool) -> (State, State, String) {
    let ops = test_state(db.clone(), true);
    let mut site = test_state(db.clone(), false);
    site.origin = "https://localhost:9001".into();
    let password = secret();
    migrate(&ops, &password).await.unwrap();
    bridge::migrate(db).await.unwrap();
    sqlx::raw_sql(TRACE_FIXTURE).execute(db).await.unwrap();
    sqlx::raw_sql("ALTER TABLE holds ADD COLUMN created_at bigint NOT NULL DEFAULT console_now_ms();
        CREATE TABLE balances(account text PRIMARY KEY,currency text,available bigint,held bigint,deposited bigint);
        CREATE TABLE api_keys(key_id text PRIMARY KEY,account text,status text,hash text,prefix text,created_at bigint);")
        .execute(db).await.unwrap();
    (site, ops, password)
}

async fn operators(ops: &State, profiles: &[&str]) -> Vec<Client> {
    let users: Vec<Value> = profiles
        .iter()
        .map(|p| json!({"username":format!("ops.{p}"),"profile":p,"password":secret()}))
        .collect();
    let grants: Vec<access::Operator> = serde_json::from_value(json!(users)).unwrap();
    access::bootstrap(ops, &grants).await.unwrap();
    let mut staff = Vec::new();
    for user in users {
        let session = Client::login(
            ops,
            user["username"].as_str().unwrap(),
            user["password"].as_str().unwrap(),
            200,
        )
        .await;
        assert_eq!(
            session.get(ops, "/ops/v1/access", 200).await["profile"],
            user["profile"]
        );
        staff.push(session);
    }
    staff
}

async fn cross_account(
    site: &State,
    ops: &State,
    alice: &Client,
    bob: &Client,
    owner: &Client,
    id: &str,
) {
    let uri = format!("/v1/requests/{id}");
    assert_eq!(alice.get(site, &uri, 200).await["status"], "settled");
    assert_eq!(
        bob.get(site, &uri, 404).await,
        json!({"error":"request_not_found"})
    );
    for resource in ["balance", "ledger", "usage", "keys"] {
        bob.get(
            site,
            &format!("/console/v1/{resource}?account={}", alice.account),
            400,
        )
        .await;
    }
    bob.post(
        site,
        "/console/v1/keys/revoke",
        json!({"key_id":"a".repeat(32),"prefix":"a".repeat(8)}),
        404,
    )
    .await;
    alice.get(site, "/ops/v1/operators", 404).await;
    alice.get(ops, "/ops/v1/operators", 401).await;
    owner.get(ops, "/console/v1/balance", 404).await;
    owner.get(site, "/console/v1/balance", 401).await;
    let mut renamed = Client {
        cookie: alice.cookie.replace("bc_session", "bc_ops"),
        ..Client::default()
    };
    renamed.get(ops, "/ops/v1/operators", 401).await;
    renamed.cookie = owner.cookie.replace("bc_ops", "bc_session");
    renamed.get(site, "/console/v1/balance", 401).await;
    sqlx::query("UPDATE api_keys SET status='revoked' WHERE account=$1")
        .bind(&alice.account)
        .execute(&site.db)
        .await
        .unwrap();
    alice.get(site, &uri, 401).await;
    alice.get(site, "/v1/models", 401).await;
}

#[tokio::test]
async fn role_sessions_are_separate_and_denials_are_redacted() {
    let (db, name, _slot, _database) = isolated_pool().await;
    let (site, ops, password) = setup(&db).await;
    let host: access::Operator =
        serde_json::from_value(json!({"username":"ops.host","password":secret(),"profile":"host"}))
            .unwrap();
    assert_eq!(
        access::bootstrap(&ops, &[host]).await.unwrap_err().status,
        422
    );
    Client::login(&ops, "ops.host", &secret(), 401).await;
    Client::login(&site, "admin", &password, 401).await;
    let staff = operators(&ops, &["support", "auditor", "finance", "catalog"]).await;
    let [support, auditor, finance, catalog] = staff.as_slice() else {
        unreachable!()
    };
    let owner = Client::login(&ops, "admin", &password, 200).await;
    assert_eq!(
        owner.get(&ops, "/ops/v1/access", 200).await["profile"],
        "owner"
    );
    let alice = customer(&site, "alice", "a", 500).await;
    let bob = customer(&site, "bob", "b", 700).await;
    let id = format!("bc_{}", "k".repeat(43));
    cross_account(&site, &ops, &alice, &bob, &owner, &id).await;
    let trace = format!(
        "/ops/v1/request-trace?account={}&request_id={id}",
        alice.account
    );
    for reader in [&owner, auditor] {
        let item = reader.get(&ops, &trace, 200).await;
        assert_eq!(item["charge_usd_nanos"], "200000");
        assert!(!item.to_string().contains("do-not-export"));
    }
    for denied in [finance, support, catalog] {
        denied.get(&ops, &trace, 403).await;
        denied.get(&ops, "/ops/v1/audit", 403).await;
    }
    for denied in &staff {
        denied.get(&ops, "/ops/v1/operators", 403).await;
        denied
            .post(
                &ops,
                "/ops/v1/operators/profile",
                json!({"account":denied.account,"profile":"owner","revision":1}),
                403,
            )
            .await;
    }
    owner.get(&ops, "/ops/v1/operators", 200).await;
    let markers = json!({"password":password,"prompt":"private-message","response":"private-output","credit_id":bob.key});
    assert_eq!(
        owner
            .post(&ops, "/ops/v1/credits", markers.clone(), 403)
            .await["error"],
        "approval_required"
    );
    finance.post(&ops, "/ops/v1/credits", markers, 403).await;
    let disable = json!({"account":bob.account,"enabled":false});
    for denied in [auditor, finance, catalog] {
        denied
            .post(&ops, "/ops/v1/accounts/status", disable.clone(), 403)
            .await;
    }
    bob.get(&site, "/console/v1/balance", 200).await;
    support
        .post(&ops, "/ops/v1/accounts/status", disable, 200)
        .await;
    bob.get(&site, "/console/v1/balance", 401).await;
    bob.get(&site, &format!("/v1/requests/{id}"), 401).await;
    alice.get(&site, "/console/v1/balance", 200).await;
    let records = auditor.get(&ops, "/ops/v1/audit", 200).await;
    let audit = records["audit"].as_array().unwrap();
    for denied in [support, finance, catalog] {
        assert!(audit.iter().any(|item| item["account"] == denied.account
            && item["status"] == 403
            && item["action"] == "request-trace"
            && item["target"] == ""));
    }
    let all = records.to_string();
    for sensitive in [
        &password,
        &bob.key,
        &owner.csrf,
        owner.cookie.split_once('=').unwrap().1,
        &id,
        "private-message",
        "private-output",
        "do-not-export",
    ] {
        assert!(!all.contains(sensitive));
    }
    remove_schema(&db, name).await;
}

mod recovery;
