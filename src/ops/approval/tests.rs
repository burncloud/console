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
    CREATE TABLE balances(account TEXT,currency TEXT);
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
