//! Run the same executable against an isolated restored wallet. No live transfer credentials.
use super::{
    customer, isolated_pool, json, operators, remove_schema, setup, test_state, Client, PgPool,
    State, Value,
};
use crate::{ops, stripe};

const GATE: &str = "/ops/v1/token-gate";
const ALERTS: &str = "/ops/v1/alerts";
const ACK: &str = "/ops/v1/alerts/ack";
const CHAT: &str = "/v1/chat/completions";
const RESUME: &str = "/ops/v1/approvals/recover";

async fn pause(ops: &State, owner: &Client, support: &Client, finance: &Client) {
    assert_eq!(
        owner.get(ops, GATE, 200).await,
        json!({"revision":0,"paused":false})
    );
    sqlx::raw_sql(ops::HEALTH_SCHEMA)
        .execute(&ops.db)
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(owner.get(ops, "/ops/v1/health", 200).await["relay"], false);
    }
    let alerts = support.get(ops, ALERTS, 200).await;
    assert_eq!(alerts["alerts"].as_array().unwrap().len(), 1);
    let failure = &alerts["alerts"][0];
    assert_eq!(failure["source"], "dependencies");
    let ack = json!({"id":failure["id"]});
    finance.post(ops, ACK, ack.clone(), 403).await;
    let receipt = support.post(ops, ACK, ack.clone(), 200).await;
    assert_eq!(receipt["acknowledged_by"], support.account);
    assert_eq!(receipt["late"], false);
    let delay =
        receipt["acknowledged_at"].as_i64().unwrap() - failure["opened_at"].as_i64().unwrap();
    assert!((0..=300_000).contains(&delay));
    eprintln!("dependency_alert_ack_ms={delay}");
    assert_eq!(support.post(ops, ACK, ack.clone(), 200).await, receipt);
    owner.post(ops, ACK, ack, 409).await;
    let command = json!({"revision":0,"paused":true});
    support.post(ops, GATE, command.clone(), 403).await;
    let paused = owner.post(ops, GATE, command.clone(), 200).await;
    assert_eq!(paused, json!({"revision":1,"paused":true}));
    owner.post(ops, GATE, command, 409).await;
    owner
        .post(ops, GATE, json!({"revision":1,"paused":false}), 409)
        .await;
    let alerts = support.get(ops, ALERTS, 200).await;
    let event = &alerts["alerts"][0];
    assert_eq!(event["opened_by"], owner.account);
    assert_eq!(event["source"], "token_pause");
    assert_eq!(
        support.post(ops, ACK, json!({"id":event["id"]}), 200).await["late"],
        false
    );
}

async fn check_paused(site: &State, customer: &Client, unknown: &str) {
    for idempotency in [None, Some("new-request")] {
        let caller = Client {
            key: customer.key.clone(),
            csrf: "fixture".to_owned(),
            idempotency,
            ..Client::default()
        };
        let reply = caller.post(site, CHAT, json!({"model":"pilot"}), 503).await;
        assert_eq!(reply["error"], "token_admission_paused");
    }
    let play =
        json!({"key":customer.key,"model":"pilot","prompt":"sensitive-input","max_tokens":8});
    assert_eq!(
        customer.post(site, "/console/v1/play", play, 503).await["error"],
        "token_admission_paused"
    );
    let settled = format!("/v1/requests/bc_{}", "k".repeat(43));
    assert_eq!(customer.get(site, &settled, 200).await["status"], "settled");
    assert_eq!(
        customer.get(site, unknown, 200).await["status"],
        "pending_review"
    );
    customer.get(site, "/console/v1/balance", 200).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM console_chat_submissions")
        .fetch_one(&site.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

async fn lost_receipt(ops: &State, owner: &Client, finance: &Client, alice: &Client) -> Value {
    let account = &alice.account;
    ops::approval::migrate(&ops.db).await.unwrap();
    sqlx::raw_sql("ALTER TABLE entries ADD COLUMN at bigint NOT NULL DEFAULT console_now_ms();
        CREATE TABLE credits(account text,credit_id text,currency text,amount bigint,at bigint,PRIMARY KEY(account,credit_id));")
        .execute(&ops.db).await.unwrap();
    let request = json!({"action":"credits","account":account,"credit_id":"fixture-credit","amount":"0.0000001"});
    let order = finance
        .post(ops, "/ops/v1/approvals/request", request.clone(), 200)
        .await;
    let confirm = "/ops/v1/approvals/confirm";
    let id = json!({"id":order["id"]});
    assert_eq!(
        finance.post(ops, confirm, id.clone(), 403).await["error"],
        "self_approval"
    );
    assert_eq!(
        owner.post(ops, confirm, id.clone(), 503).await["error"],
        "approval_uncertain"
    );
    finance
        .post(ops, "/ops/v1/approvals/request", request, 409)
        .await;
    let mut tx = ops.db.begin().await.unwrap();
    sqlx::query("INSERT INTO credits VALUES($1,'fixture-credit','usd',100,console_now_ms())")
        .bind(account)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO entries(id,account_id,account_kind,direction,reference_kind,reference,currency,amount,at)
        SELECT 2,NULL,'funding','debit','credit',credit_id,currency,amount,at FROM credits UNION ALL
        SELECT 3,account,'available','credit','credit',credit_id,currency,amount,at FROM credits")
        .execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE balances SET available=available+100,deposited=deposited+100 WHERE account=$1",
    )
    .bind(account)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn recover(ops: &State, owner: &Client, finance: &Client, id: Value) {
    let uri = "/ops/v1/approval-balances";
    let pending = finance.get(ops, uri, 200).await;
    let observed = &pending["observations"][0];
    assert_eq!(observed["status"], "uncertain");
    assert_eq!(observed["balance_before"]["available"], "500");
    assert!(observed["balance_after"].is_null());
    finance.post(ops, RESUME, id.clone(), 403).await;
    assert_eq!(
        owner.post(ops, RESUME, id.clone(), 200).await["status"],
        "applied"
    );
    owner.post(ops, RESUME, id, 409).await;
    let applied = finance.get(ops, uri, 200).await;
    let row = &applied["observations"][0];
    assert_eq!(row["requester"], finance.account);
    assert_eq!(row["reviewer"], owner.account);
    assert_eq!(row["balance_before"], observed["balance_before"]);
    assert_eq!(row["balance_after"]["available"], "600");
    let evidence:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM credits),count(*),
      sum(CASE WHEN direction='credit' THEN amount ELSE -amount END)::bigint FROM entries WHERE reference='fixture-credit'")
      .fetch_one(&ops.db).await.unwrap();
    assert_eq!(evidence, (1, 2, 0));
}

fn payment_site(db: &PgPool, port: u16) -> State {
    let mut site = test_state(db.clone(), false);
    site.port = port;
    site.bearer = "relay-token".into();
    site.stripe = Some(stripe::Stripe::test(
        "sk_test_example_key",
        "whsec_test_secret_value",
    ));
    site
}

async fn callback(state: &State) -> Vec<u8> {
    stripe::migrate(&state.db).await.unwrap();
    sqlx::query("INSERT INTO balances VALUES('u_customer','usd',0,0,0)")
        .execute(&state.db)
        .await
        .unwrap();
    let payment = stripe::create(state, "u_customer", br#"{"amount":"10.50"}"#)
        .await
        .unwrap();
    let event = stripe::tests::paid_event(
        "evt_restore",
        payment["payment_id"].as_str().unwrap(),
        payment["session_id"].as_str().unwrap(),
    );
    let result = stripe::webhook(state, &stripe::tests::signed(&event), &event)
        .await
        .unwrap();
    assert_eq!(result["outcome"], "applied");
    event
}

#[tokio::test]
async fn token_pause_and_same_build_recovery_preserve_balances_and_receipts() {
    let (db, name, _slot, database) = isolated_pool().await;
    let (site, ops, password) = setup(&db).await;
    let owner = Client::login(&ops, "admin", &password, 200).await;
    let staff = operators(&ops, &["finance", "support"]).await;
    let [finance, support] = staff.as_slice() else {
        unreachable!()
    };
    let alice = customer(&site, "alice", "a", 500).await;
    let failed = alice.post(&site, CHAT, json!({"model":"pilot"}), 502).await;
    let unknown = failed["status_url"].as_str().unwrap();
    pause(&ops, &owner, support, finance).await;
    check_paused(&site, &alice, unknown).await;
    let id = lost_receipt(&ops, &owner, finance, &alice).await;
    let (port, seen) = stripe::tests::mock_relay().await;
    let event = callback(&payment_site(&db, port)).await;
    db.close().await;
    #[cfg(unix)]
    let restored = crate::test_database::restore(&database, &name);
    #[cfg(not(unix))]
    let restored: Option<crate::test_database::Database> = None;
    eprintln!("isolated_pg_dump_restore={}", restored.is_some());
    let url = &restored.as_ref().unwrap_or(&database).url;
    let copy = super::super::schema_pool(url, name.clone()).await;
    let mut site = test_state(copy.clone(), false);
    site.origin = "https://localhost:9001".into();
    let ops = test_state(copy.clone(), true);
    crate::migrate_console(&site, password.clone())
        .await
        .unwrap();
    let restored_staff = operators(&ops, &["finance", "support"]).await;
    finance.get(&ops, "/ops/v1/access", 401).await;
    let [finance, support] = restored_staff.as_slice() else {
        unreachable!()
    };
    crate::bridge::migrate(&copy).await.unwrap();
    let owner = Client::login(&ops, "admin", &password, 200).await;
    assert_eq!(
        owner.get(&ops, GATE, 200).await,
        json!({"revision":1,"paused":true})
    );
    check_paused(&site, &alice, unknown).await;
    let replay = stripe::webhook(
        &payment_site(&copy, port),
        &stripe::tests::signed(&event),
        &event,
    )
    .await
    .unwrap();
    assert_eq!(replay["duplicate"], true);
    assert_eq!(seen.lock().await.len(), 1);
    recover(&ops, &owner, finance, id).await;
    assert_eq!(
        alice.get(&site, "/console/v1/balance", 200).await["available"],
        "600"
    );
    owner
        .post(&ops, GATE, json!({"revision":1,"paused":false}), 200)
        .await;
    let alerts = support.get(&ops, ALERTS, 200).await;
    let pause = &alerts["alerts"][0];
    assert_eq!(pause["pause_revision"], 1);
    assert_eq!(pause["resume_revision"], 2);
    assert_eq!(pause["acknowledged_by"], support.account);
    assert_eq!(pause["closed_by"], owner.account);
    assert_eq!(pause["late"], false);
    assert_eq!(
        alice.post(&site, CHAT, json!({"model":"pilot"}), 409).await["status"],
        "pending_review"
    );
    sqlx::query(
        "UPDATE console_ops_alerts SET opened_at=opened_at-300001 WHERE source='dependencies'",
    )
    .execute(&copy)
    .await
    .unwrap();
    assert_eq!(
        support.get(&ops, ALERTS, 200).await["alerts"][1]["late"],
        true
    );
    remove_schema(&copy, name).await;
}
