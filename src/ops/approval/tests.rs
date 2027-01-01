//! Coverage includes a committed decision without a relay call, an unavailable relay,
//! concurrent submissions and the effects of changing operator grants.
use super::*;
use sqlx::{postgres::PgPoolOptions, AssertSqlSafe};

fn operator(name: &str) -> Actor {
    Actor {
        account: name.into(),
        username: name.into(),
        role: "admin".into(),
    }
}

fn payment() -> Value {
    json!({"action":"credits","credit_id":"local-1","amount":"1.000000001","account":"u_test"})
}

fn hold() -> Value {
    json!({"action":"holds/settle","hold_id":"h1","request_id":"r1","kind":"usage_unreadable",
           "account":"u_test","reference":"R-1","amount_nanos":"100"})
}

#[test]
fn review_takes_only_a_canonical_positive_identifier() {
    assert_eq!(id(&json!({"id":"123"})), Ok(123));
    for bad in [
        "",
        "1 ",
        " 1",
        "0",
        "00",
        "001",
        "-1",
        "+1",
        "1e2",
        "9223372036854775808",
    ] {
        assert_eq!(id(&json!({"id":bad})), Err(invalid()));
    }
    assert_eq!(id(&json!({"id":12})), Err(invalid()));
    assert_eq!(id(&json!({"id":"1","account":"u_other"})), Err(invalid()));
    assert_eq!(id(&json!({"id":"1","amount":"0.1"})), Err(invalid()));
}

#[test]
fn financial_input_is_flat_exact_and_bounded() {
    assert_eq!(validate(&payment()), Ok(()));
    assert_eq!(validate(&hold()), Ok(()));
    for (field, bad) in [
        ("amount", json!("9223372036.854775808")),
        ("amount", json!(0.1)),
        ("amount", json!("0.000000000")),
        ("credit_id", json!("bad id")),
        ("account", json!(" ")),
        ("account", json!("a".repeat(513))),
        ("action", json!("keys/limits")),
        ("password", json!("never accepted")),
    ] {
        let mut op = payment();
        op[field] = bad;
        assert_eq!(validate(&op), Err(invalid()));
    }
    let mut op = hold();
    for amount in ["1.1", "+1", "-1", "0", "9223372036854775808"] {
        op["amount_nanos"] = json!(amount);
        assert_eq!(validate(&op), Err(invalid()));
    }
    op["amount_nanos"] = json!("0");
    op["kind"] = json!("settle_unfinished");
    assert_eq!(validate(&op), Ok(()));
    op["action"] = json!("holds/release");
    op["amount_nanos"] = Value::Null;
    assert_eq!(validate(&op), Err(invalid()));
    op["kind"] = json!("usage_unreadable");
    assert_eq!(validate(&op), Ok(()));
}

const FIXTURE: &str = "
    CREATE FUNCTION console_now_ms() RETURNS bigint LANGUAGE sql STABLE AS $$
        SELECT floor(extract(epoch FROM statement_timestamp())*1000)::bigint
    $$;
    CREATE TABLE console_accounts(account TEXT PRIMARY KEY, username TEXT NOT NULL,
        role TEXT NOT NULL DEFAULT 'admin', operator_profile TEXT NOT NULL,
        profile_revision BIGINT NOT NULL DEFAULT 1, enabled BOOLEAN NOT NULL DEFAULT TRUE,
        provisioned BOOLEAN NOT NULL DEFAULT TRUE);
    INSERT INTO console_accounts(account,username,operator_profile)
        VALUES('a','a','owner'), ('b','b','finance'), ('c','c','auditor');
    CREATE TABLE balances(account TEXT,currency TEXT,available bigint,held bigint,deposited bigint);
";

async fn fixture() -> (State, String, crate::test_database::Database) {
    let database = crate::test_database::acquire();
    let db = PgPoolOptions::new()
        .max_connections(2)
        .connect(&database.url)
        .await
        .unwrap();
    let mut left = db.acquire().await.unwrap();
    let mut right = db.acquire().await.unwrap();
    let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *left)
        .await
        .unwrap();
    let schema = format!("approval_{backend}");
    sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&mut *left)
        .await
        .unwrap();
    for conn in [&mut *left, &mut *right] {
        sqlx::query("SELECT set_config('search_path',$1,false)")
            .bind(&schema)
            .execute(conn)
            .await
            .unwrap();
    }
    sqlx::raw_sql(FIXTURE).execute(&mut *left).await.unwrap();
    drop((left, right));
    migrate(&db).await.unwrap();
    (crate::test_state(db, true), schema, database)
}

async fn cleanup(state: State, schema: String) {
    sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&state.db)
        .await
        .unwrap();
}

async fn first(state: &State) -> Value {
    query::rows(&state.db, LIST, "approvals", "").await.unwrap()["approvals"][0].clone()
}

#[tokio::test]
async fn operator_identity_grant_and_separation_are_rechecked() {
    let (state, schema, _database) = fixture().await;
    let a = operator("a");
    let b = operator("b");
    let c = operator("c");
    assert_eq!(
        request(&state, &c, &payment()).await,
        Err(ApiError::new(403, "forbidden"))
    );
    let created = request(&state, &a, &payment()).await.unwrap();
    assert_eq!(created, json!({"id":"1","status":"pending"}));
    assert_eq!(first(&state).await["request"], payment());
    for confirm in [true, false] {
        assert_eq!(
            decide(&state, &a, 1, confirm).await,
            Err(ApiError::new(403, "self_approval"))
        );
        assert_eq!(
            decide(&state, &c, 1, confirm).await,
            Err(ApiError::new(403, "forbidden"))
        );
    }
    assert_eq!(first(&state).await["reviewer"], Value::Null);
    sqlx::query("UPDATE console_accounts SET enabled=false WHERE account='a'")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        decide(&state, &b, 1, true).await,
        Err(ApiError::new(403, "requester_forbidden"))
    );
    sqlx::query("UPDATE console_accounts SET enabled=true,profile_revision=3 WHERE account='a'")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        decide(&state, &b, 1, true).await,
        Err(ApiError::new(403, "requester_forbidden"))
    );
    assert_eq!(
        decide(&state, &b, 1, false).await.unwrap(),
        json!({"id":"1","status":"rejected"})
    );
    let row = first(&state).await;
    assert_eq!(row["reviewer"], "b");
    assert!(row["reviewed_at"].is_i64());
    assert_eq!(
        decide(&state, &b, 1, true).await,
        Err(ApiError::new(409, "approval_closed"))
    );
    assert_eq!(
        request(&state, &a, &payment()).await.unwrap()["status"],
        "pending"
    );
    cleanup(state, schema).await;
}

#[tokio::test]
async fn settlement_and_release_share_one_claim_that_survives_restart() {
    let (state, schema, _database) = fixture().await;
    let a = operator("a");
    let b = operator("b");
    request(&state, &a, &hold()).await.unwrap();
    let mut release = hold();
    release["action"] = json!("holds/release");
    release["amount_nanos"] = Value::Null;
    let conflict = Err(ApiError::new(409, "approval_conflict"));
    assert_eq!(request(&state, &b, &release).await, conflict);
    assert_eq!(claim(&state, &b, 1, true).await.unwrap(), hold());
    migrate(&state.db).await.unwrap();
    assert_eq!(first(&state).await["status"], "uncertain");
    assert_eq!(request(&state, &a, &release).await, conflict);
    assert_eq!(request(&state, &a, &hold()).await, conflict);
    for confirm in [false, true] {
        assert_eq!(
            decide(&state, &b, 1, confirm).await,
            Err(ApiError::new(409, "approval_closed"))
        );
    }
    cleanup(state, schema).await;
}

#[tokio::test]
async fn definitive_rejection_and_transport_failure_have_different_retry_rules() {
    let (state, schema, _database) = fixture().await;
    let a = operator("a");
    let b = operator("b");
    request(&state, &a, &payment()).await.unwrap();
    assert_eq!(
        decide(&state, &b, 1, true).await,
        Err(ApiError::new(409, "account_pending"))
    );
    assert_eq!(first(&state).await["status"], "failed");
    sqlx::query("INSERT INTO balances VALUES ('u_test','usd')")
        .execute(&state.db)
        .await
        .unwrap();
    request(&state, &a, &payment()).await.unwrap();
    assert_eq!(decide(&state, &b, 2, true).await, Err(uncertain()));
    assert_eq!(first(&state).await["status"], "uncertain");
    let mut changed = payment();
    changed["amount"] = json!("2");
    assert_eq!(
        request(&state, &a, &changed).await,
        Err(ApiError::new(409, "approval_conflict"))
    );
    cleanup(state, schema).await;
}

#[tokio::test]
async fn distinct_connections_have_exactly_one_winner() {
    let (state, schema, _database) = fixture().await;
    let a = operator("a");
    let b = operator("b");
    let input = payment();
    let (one, two) = tokio::join!(request(&state, &a, &input), request(&state, &a, &input));
    let success = match (one, two) {
        (Ok(row), Err(e)) | (Err(e), Ok(row)) => {
            assert_eq!(e, ApiError::new(409, "approval_conflict"));
            row
        }
        _ => panic!("one order must win"),
    };
    let number = success["id"].as_str().unwrap().parse::<i64>().unwrap();
    let (one, two) = tokio::join!(
        claim(&state, &b, number, true),
        claim(&state, &b, number, false)
    );
    match (one, two) {
        (Ok(row), Err(e)) | (Err(e), Ok(row)) => {
            assert_eq!(e, ApiError::new(409, "approval_closed"));
            assert_eq!(row, input);
        }
        _ => panic!("one review must win"),
    }
    cleanup(state, schema).await;
}

const BOOKS:&str="
CREATE TABLE credits(account text,credit_id text,currency text,amount bigint,at bigint);
CREATE TABLE entries(id bigint GENERATED ALWAYS AS IDENTITY, reference text,reference_kind text,
    account_kind text,account_id text,entry_key text,direction text,currency text,amount bigint,
    at bigint,basis_id bigint);
CREATE TABLE holds(account text,request text,hold_token text,state text,hold_key text,amount bigint,currency text);
CREATE TABLE hold_settlement_contexts(account text,request text,basis_id bigint,resolved_amount bigint,resolved_currency text);
CREATE TABLE relay_pending_releases(account text,request text,hold_token text);
CREATE TABLE relay_pending_charges(account text,request text,hold_token text);
CREATE TABLE settlement_bases(id bigint, model text);
INSERT INTO balances VALUES ('u_test','usd');
INSERT INTO settlement_bases VALUES (10,'model'),(20,'model'),(30,'other');
INSERT INTO holds VALUES ('u_test','r1','h1','open','key',50,'usd');
INSERT INTO hold_settlement_contexts VALUES ('u_test','r1',10,NULL,NULL);
INSERT INTO entries VALUES
(DEFAULT,'r1','request','available','u_test','key','debit','usd',50,1,NULL),
(DEFAULT,'r1','request','held','u_test','key','credit','usd',50,1,NULL);
";

#[tokio::test]
async fn explicit_recovery_excludes_inflight_claims_and_checks_grant_before_retry() {
    let (state, schema, _database) = fixture().await;
    sqlx::raw_sql(BOOKS).execute(&state.db).await.unwrap();
    let a = operator("a");
    let b = operator("b");
    request(&state, &a, &payment()).await.unwrap();
    let closed = Err(ApiError::new(409, "approval_closed"));
    assert_eq!(process(&state, &b, 1, Action::Recover).await, closed);
    let lease = recovery::Lease::acquire(&state.db, 1).await.unwrap();
    let busy = Err(ApiError::new(409, "approval_busy"));
    assert_eq!(decide(&state, &b, 1, true).await, busy);
    assert_eq!(claim(&state, &b, 1, true).await.unwrap(), payment());
    assert_eq!(process(&state, &b, 1, Action::Recover).await, busy);
    lease.release().await.unwrap();
    assert_eq!(
        process(&state, &a, 1, Action::Recover).await,
        Err(ApiError::new(403, "self_approval"))
    );
    sqlx::query("UPDATE console_accounts SET profile_revision=9 WHERE account='a'")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        process(&state, &b, 1, Action::Recover).await,
        Err(ApiError::new(403, "requester_forbidden"))
    );
    sqlx::raw_sql(
        "
       INSERT INTO credits VALUES ('u_test','local-1','usd',1000000001,20);
       INSERT INTO entries VALUES
       (DEFAULT,'local-1','credit','available','u_test',NULL,'credit','usd',1000000001,20,NULL);
    ",
    )
    .execute(&state.db)
    .await
    .unwrap();
    assert_eq!(
        process(&state, &b, 1, Action::Recover).await,
        Err(uncertain())
    );
    assert_eq!(first(&state).await["status"], "uncertain");
    sqlx::query(
        "INSERT INTO entries VALUES
       (DEFAULT,'local-1','credit','funding',NULL,NULL,'debit','usd',1000000001,20,NULL)",
    )
    .execute(&state.db)
    .await
    .unwrap();
    assert_eq!(
        process(&state, &b, 1, Action::Recover).await.unwrap(),
        json!({"id":"1","status":"applied"})
    );
    assert_eq!(process(&state, &b, 1, Action::Recover).await, closed);
    assert_eq!(first(&state).await["reviewer"], "b");
    cleanup(state, schema).await;
}

#[tokio::test]
async fn recovery_only_advances_a_matching_manual_settlement() {
    use recovery::{inspect, retry, Evidence};
    let (state, schema, _database) = fixture().await;
    let mut db = state.db.acquire().await.unwrap();
    sqlx::raw_sql(BOOKS).execute(&mut *db).await.unwrap();
    let order = hold();
    let mut release = order.clone();
    release["action"] = json!("holds/release");
    release["amount_nanos"] = Value::Null;
    assert_eq!(inspect(&mut db, &order).await, Ok(Evidence::Open));
    assert_eq!(inspect(&mut db, &release).await, Ok(Evidence::Open));
    sqlx::query("UPDATE hold_settlement_contexts SET resolved_currency='usd',resolved_amount=100")
        .execute(&mut *db)
        .await
        .unwrap();
    let proof = inspect(&mut db, &order).await.unwrap();
    assert_eq!(proof, Evidence::Confirmed);
    let original = hold();
    let mut advanced = original.clone();
    advanced["kind"] = json!("settle_unfinished");
    assert_eq!(retry(&order, proof), advanced);
    assert_eq!(order, original);
    assert_eq!(inspect(&mut db, &advanced).await, Ok(Evidence::Open));
    assert_eq!(inspect(&mut db, &release).await, Err(uncertain()));
    for (field, other) in [
        ("amount_nanos", "101"),
        ("account", "other"),
        ("hold_id", "h2"),
        ("request_id", "r2"),
    ] {
        let mut bad = order.clone();
        bad[field] = json!(other);
        assert_eq!(inspect(&mut db, &bad).await, Err(uncertain()));
    }
    sqlx::raw_sql(
        "
       UPDATE holds SET state='settled';
       INSERT INTO entries VALUES
       (DEFAULT,'r1','request','available','u_test','key','debit','usd',50,2,20),
       (DEFAULT,'r1','request','held','u_test','key','credit','usd',50,2,20),
       (DEFAULT,'r1','request','held','u_test','key','debit','usd',100,2,20),
       (DEFAULT,'r1','request','revenue',NULL,'key','credit','usd',100,2,20);
    ",
    )
    .execute(&mut *db)
    .await
    .unwrap();
    assert_eq!(inspect(&mut db, &order).await, Ok(Evidence::Posted));
    assert_eq!(inspect(&mut db, &release).await, Err(uncertain()));
    for edit in [
        "UPDATE entries SET basis_id=30 WHERE account_kind='revenue'",
        "UPDATE entries SET basis_id=20,amount=99 WHERE account_kind='revenue'",
        "UPDATE entries SET amount=100,currency='cny' WHERE account_kind='revenue'",
        "UPDATE entries SET currency='usd' WHERE account_kind='revenue';
         INSERT INTO relay_pending_releases VALUES ('u_test','r1','h1')",
    ] {
        sqlx::raw_sql(edit).execute(&mut *db).await.unwrap();
        assert_eq!(inspect(&mut db, &order).await, Err(uncertain()));
    }
    drop(db);
    cleanup(state, schema).await;
}

#[tokio::test]
async fn released_hold_cannot_be_confused_with_a_zero_settlement() {
    use recovery::{inspect, Evidence};
    let (state, schema, _database) = fixture().await;
    let mut db = state.db.acquire().await.unwrap();
    sqlx::raw_sql(BOOKS).execute(&mut *db).await.unwrap();
    let mut settle = hold();
    settle["amount_nanos"] = json!("0");
    settle["kind"] = json!("settle_unfinished");
    let mut release = hold();
    release["action"] = json!("holds/release");
    release["amount_nanos"] = Value::Null;
    sqlx::raw_sql(
        "
       UPDATE holds SET state='released';
       INSERT INTO entries VALUES
       (DEFAULT,'r1','request','held','u_test','key','debit','usd',50,2,NULL),
       (DEFAULT,'r1','request','available','u_test','key','credit','usd',50,2,NULL);
    ",
    )
    .execute(&mut *db)
    .await
    .unwrap();
    assert_eq!(inspect(&mut db, &release).await, Ok(Evidence::Posted));
    assert_eq!(inspect(&mut db, &settle).await, Err(uncertain()));
    sqlx::raw_sql(
        "
       UPDATE holds SET state='settled';
       UPDATE hold_settlement_contexts SET resolved_currency='usd',resolved_amount=0;
       UPDATE entries SET basis_id=20 WHERE at=2;
    ",
    )
    .execute(&mut *db)
    .await
    .unwrap();
    assert_eq!(inspect(&mut db, &release).await, Err(uncertain()));
    assert_eq!(inspect(&mut db, &settle).await, Ok(Evidence::Posted));
    drop(db);
    cleanup(state, schema).await;
}

#[test]
fn payment_namespace_matches_exactly_one_hex_digest() {
    for realm in ["mock", "demo"] {
        let name = format!("awx-{realm}-{}", "a3".repeat(32));
        for reference in [name.clone(), name.to_ascii_uppercase()] {
            let body = json!({"credit_id":reference});
            assert_eq!(
                check_test_payment(Funding::Approval, &body),
                Err(ApiError::new(403, "test_payment_disabled"))
            );
            assert_eq!(check_test_payment(Funding::TestReceipts, &body), Ok(()));
        }
        for ordinary in [
            &name[..name.len() - 1],
            &format!("{name}1"),
            &format!("{}g", &name[..name.len() - 1]),
        ] {
            assert_eq!(
                check_test_payment(Funding::Approval, &json!({"credit_id":ordinary})),
                Ok(())
            );
        }
    }
}

#[tokio::test]
async fn test_receipt_has_one_global_claim_and_disabled_recovery_cannot_retry() {
    let (mut state, schema, _database) = fixture().await;
    let requester = operator("a");
    let reviewer = operator("b");
    let mut left = payment();
    let receipt = format!("awx-mock-{}", "e".repeat(64));
    left["credit_id"] = json!(receipt);
    let mut right = left.clone();
    right["account"] = json!("u_other");
    right["credit_id"] = json!(receipt.to_ascii_uppercase());
    let blocked = ApiError::new(403, "test_payment_disabled");
    assert_eq!(
        request(&state, &requester, &left).await.unwrap_err(),
        blocked
    );
    state.funding = Funding::TestReceipts;
    let (one, two) = tokio::join!(
        request(&state, &requester, &left),
        request(&state, &requester, &right)
    );
    let winner = match (one, two) {
        (Ok(row), Err(e)) | (Err(e), Ok(row)) => {
            assert_eq!(e, ApiError::new(409, "approval_conflict"));
            row
        }
        _ => panic!("one cross-account claim must win"),
    };
    let number = winner["id"].as_str().unwrap().parse::<i64>().unwrap();
    state.funding = Funding::Approval;
    assert_eq!(
        claim(&state, &reviewer, number, true).await.unwrap_err(),
        blocked
    );
    assert_eq!(first(&state).await["status"], "pending");
    state.funding = Funding::TestReceipts;
    claim(&state, &reviewer, number, true).await.unwrap();
    migrate(&state.db).await.unwrap();
    for candidate in [&left, &right] {
        assert_eq!(
            request(&state, &requester, candidate).await,
            Err(ApiError::new(409, "approval_conflict"))
        );
    }
    state.funding = Funding::Approval;
    assert_eq!(
        process(&state, &reviewer, number, Action::Recover)
            .await
            .unwrap_err(),
        blocked
    );
    assert_eq!(first(&state).await["status"], "uncertain");
    state.funding = Funding::LegacyDirect;
    let mut direct = left;
    direct.as_object_mut().unwrap().remove("action");
    assert_eq!(
        super::super::credit(&state, &direct).await.unwrap_err(),
        blocked
    );
    cleanup(state, schema).await;
}
