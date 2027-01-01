use super::{
    bad_login, expired, limited, login, logout, migrate, parse, random, reserve, verify, ApiError,
    PgPool, State, URL_SAFE_NO_PAD,
};
use base64::Engine;
use ring::digest::{digest, SHA256};
use serde_json::json;
use sqlx::postgres::PgPoolOptions;
use sqlx::AssertSqlSafe;
use subtle::ConstantTimeEq;

fn secret() -> String {
    URL_SAFE_NO_PAD.encode(random::<24>().unwrap())
}

fn form(username: &str, password: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"username":username,"password":password})).unwrap()
}

#[test]
fn credentials_are_unambiguous() {
    let password = secret();
    let fields = parse(&form("Person.1-2_3@Example.Com", &password)).unwrap();
    assert_eq!(fields.username, "person.1-2_3@example.com");
    assert!(bool::from(
        fields.password.as_bytes().ct_eq(password.as_bytes())
    ));
    for invalid in ["", "ab", ".abc", "a b", "a/b", "a人b", " abc", "foo\0bar"] {
        assert!(parse(&form(invalid, &password)).is_err());
    }
    for (length, valid) in [(2, false), (3, true), (96, true), (97, false)] {
        assert_eq!(parse(&form(&"x".repeat(length), &password)).is_ok(), valid);
    }
    for (length, valid) in [(9, false), (10, true), (256, true), (257, false)] {
        assert_eq!(parse(&form("person", &"x".repeat(length))).is_ok(), valid);
    }
    assert!(parse(&form("person", &format!("{password}\0"))).is_err());
    assert!(parse(&form("person", &"四".repeat(86))).is_err());
    for extra in [r#""username":"other""#, r#""key":0"#, r#""role":"admin""#] {
        let body = format!(r#"{{"username":"person","password":"{password}",{extra}}}"#);
        assert!(parse(body.as_bytes()).is_err());
    }
    assert!(parse(b"{}").is_err());
    let positional = serde_json::to_vec(&json!(["person", password])).unwrap();
    assert!(parse(&positional).is_err());
    let mut indented = b"\t\n ".to_vec();
    indented.extend(form("person", &password));
    assert!(parse(&indented).is_ok());
}

static HASH_FIXTURES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub(crate) async fn isolated_pool() -> (
    PgPool,
    String,
    tokio::sync::SemaphorePermit<'static>,
    crate::test_database::Database,
) {
    let slot = HASH_FIXTURES.acquire().await.unwrap();
    let database = crate::test_database::acquire();
    let name = format!(
        "session_test_{:032x}",
        u128::from_be_bytes(random().unwrap())
    );
    let admin = PgPool::connect(&database.url).await.unwrap();
    sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {name}")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let pool = schema_pool(&database.url, name.clone()).await;
    (pool, name, slot, database)
}

pub(crate) async fn schema_pool(url: &str, schema: String) -> PgPool {
    PgPoolOptions::new()
        .max_connections(6)
        .after_connect(move |conn, _| {
            let schema = schema.clone();
            Box::pin(async move {
                sqlx::query("SELECT set_config('search_path',$1,false)")
                    .bind(schema)
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .unwrap()
}

async fn remove_schema(db: &PgPool, name: String) {
    sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {name} CASCADE")))
        .execute(db)
        .await
        .unwrap();
    db.close().await;
}

async fn change(db: &PgPool, sql: &'static str) {
    assert_eq!(
        sqlx::query(sql).execute(db).await.unwrap().rows_affected(),
        1
    );
}

async fn customer(state: &State) -> (String, Vec<u8>) {
    let body = form("User", &secret());
    sqlx::query("CREATE TABLE balances(account TEXT PRIMARY KEY, currency TEXT NOT NULL)")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        login(state, &body, true).await.err(),
        Some(ApiError::new(503, "account_pending"))
    );
    assert_eq!(
        login(state, &form("user", &secret()), true).await.err(),
        Some(ApiError::new(409, "username_taken"))
    );
    let account = sqlx::query_scalar::<_, String>(
        "SELECT account FROM console_accounts WHERE username='user'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM console_sessions")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query("INSERT INTO balances VALUES($1,'usd')")
        .bind(&account)
        .execute(&state.db)
        .await
        .unwrap();
    (account, body)
}

async fn check_admin_login(ops: &State, site: &State) -> String {
    let password = secret();
    let admin = form("admin", &password);
    assert!(migrate(site, "").await.is_err());
    migrate(site, &password).await.unwrap();
    migrate(ops, &secret()).await.unwrap();
    assert_eq!(
        login(ops, &admin, true).await.err(),
        Some(ApiError::new(403, "forbidden"))
    );
    assert_eq!(
        login(site, &admin, true).await.err(),
        Some(ApiError::new(409, "username_taken"))
    );
    assert_eq!(login(site, &admin, false).await.err(), Some(bad_login()));
    assert_eq!(
        login(ops, &form("admin", &secret()), false).await.err(),
        Some(bad_login())
    );
    let (operator, admin_token, admin_csrf) = login(ops, &admin, false).await.unwrap();
    assert_eq!(operator.role, "admin");
    assert_eq!(
        verify(site, &admin_token, None, true).await.err(),
        Some(expired())
    );
    logout(site, &admin_token).await.unwrap();
    assert!(verify(ops, &admin_token, Some(&admin_csrf), true)
        .await
        .is_ok());
    logout(ops, &admin_token).await.unwrap();
    assert_eq!(
        verify(ops, &admin_token, None, true).await.err(),
        Some(expired())
    );

    admin_csrf
}

#[tokio::test]
async fn realms_rotation_expiry_logout_and_disable() {
    let (db, name, _slot, _database) = isolated_pool().await;
    let ops = crate::test_state(db.clone(), true);
    let site = crate::test_state(db.clone(), false);
    let admin_csrf = check_admin_login(&ops, &site).await;
    let (account, body) = customer(&site).await;
    let (actor, token, csrf) = login(&site, &body, false).await.unwrap();
    assert_eq!(actor.username, "user");
    assert_eq!(actor.account, account);
    assert_eq!(actor.role, "customer");
    assert!(token.len() == 43 && csrf.len() == 43 && token != csrf);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM console_sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stored == digest(&SHA256, token.as_bytes()).as_ref());
    assert_eq!(
        verify(&ops, &token, None, true).await.err(),
        Some(expired())
    );
    assert_eq!(verify(&site, "", None, true).await.err(), Some(expired()));
    assert_eq!(
        verify(&site, &token, Some(&admin_csrf), true).await.err(),
        Some(ApiError::new(403, "invalid_csrf"))
    );
    let (same, fetched) = verify(&site, &token, None, true).await.unwrap();
    assert_eq!(same.account, actor.account);
    assert!(bool::from(fetched.as_bytes().ct_eq(csrf.as_bytes())));
    assert!(verify(&site, &token, Some(&csrf), true).await.is_ok());

    check_limit(&site, &token).await;
    change(
        &db,
        "UPDATE console_sessions SET last_seen=console_now_ms()-1800000",
    )
    .await;
    assert_eq!(
        verify(&site, &token, None, true).await.err(),
        Some(expired())
    );
    let (_, next, rotated) = login(&site, &body, false).await.unwrap();
    assert!(next != token && rotated != csrf);
    change(
        &db,
        "UPDATE console_sessions SET issued_at=console_now_ms()-43200000",
    )
    .await;
    assert_eq!(
        verify(&site, &next, None, true).await.err(),
        Some(expired())
    );
    let (_, last, _) = login(&site, &body, false).await.unwrap();
    change(
        &db,
        "UPDATE console_accounts SET enabled=false WHERE username='user'",
    )
    .await;
    assert_eq!(login(&site, &body, false).await.err(), Some(bad_login()));
    change(
        &db,
        "UPDATE console_accounts SET enabled=true WHERE username='user'",
    )
    .await;
    assert_eq!(
        verify(&site, &last, None, true).await.err(),
        Some(expired())
    );
    let (_, updated, _) = login(&site, &body, false).await.unwrap();
    change(
        &db,
        "UPDATE console_accounts SET password_digest=salt WHERE username='user'",
    )
    .await;
    assert_eq!(
        verify(&site, &updated, None, true).await.err(),
        Some(expired())
    );
    remove_schema(&db, name).await;
}

#[tokio::test]
async fn throttling_is_concurrent_realm_scoped_and_expires() {
    let (db, name, _slot, _database) = isolated_pool().await;
    migrate(&crate::test_state(db.clone(), true), &secret())
        .await
        .unwrap();
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let db = db.clone();
        tasks.spawn(async move { reserve(&db, false, "member").await });
    }
    let mut allowed = 0;
    while let Some(task) = tasks.join_next().await {
        match task.unwrap() {
            Ok(_) => allowed += 1,
            Err(e) => assert_eq!(e, limited()),
        }
    }
    assert_eq!(allowed, 5);
    assert!(reserve(&db, true, "member").await.is_ok());
    sqlx::query("UPDATE console_attempts SET at=now()-interval '5 minutes'")
        .execute(&db)
        .await
        .unwrap();
    assert!(reserve(&db, false, "member").await.is_ok());
    sqlx::query("INSERT INTO console_attempts(role,username) SELECT 'customer','other' FROM generate_series(1,59)")
        .execute(&db).await.unwrap();
    assert_eq!(reserve(&db, false, "another").await, Err(limited()));
    assert!(reserve(&db, true, "admin").await.is_ok());
    sqlx::query("UPDATE console_attempts SET at=now()-interval '1 minute'")
        .execute(&db)
        .await
        .unwrap();
    assert!(reserve(&db, false, "another").await.is_ok());
    assert_eq!(reserve(&db, false, "other").await, Err(limited()));
    remove_schema(&db, name).await;
}

async fn check_limit(site: &State, token: &str) {
    let db = &site.db;
    change(
        db,
        "UPDATE console_sessions SET window_requests=239,window_start=console_now_ms()",
    )
    .await;
    assert!(verify(site, token, None, true).await.is_ok());
    assert_eq!(verify(site, token, None, true).await.err(), Some(limited()));
    change(
        db,
        "UPDATE console_sessions SET window_start=console_now_ms()-60000",
    )
    .await;
    assert!(verify(site, token, None, true).await.is_ok());
}

fn operator(name: &str, password: &str, profile: &str) -> crate::access::Operator {
    serde_json::from_value(json!({
        "username":name,"password":password,"profile":profile
    }))
    .unwrap()
}

fn grant(account: &str, profile: &str, revision: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({"account":account,"profile":profile,"revision":revision})).unwrap()
}

#[tokio::test]
async fn legacy_customer_collision_rolls_back_the_entire_operator_batch() {
    use crate::access::{bootstrap, list};
    let (db, name, _slot, _database) = isolated_pool().await;
    let state = crate::test_state(db.clone(), true);
    sqlx::raw_sql(
        "CREATE TABLE console_accounts (
            account TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE CHECK (username=lower(username)),
            role TEXT NOT NULL CHECK (role IN ('customer','admin')), enabled BOOLEAN NOT NULL DEFAULT true,
            created_at BIGINT NOT NULL DEFAULT 0, salt BYTEA NOT NULL, password_digest BYTEA NOT NULL,
            CHECK ((role='admin')=(username='admin')));
         INSERT INTO console_accounts(account,username,role,salt,password_digest) VALUES
           ('u_legacy','ops.legacy','customer',repeat('x',32)::bytea,repeat('y',32)::bytea),
           ('ops_admin','admin','admin',repeat('z',32)::bytea,repeat('a',32)::bytea);"
    ).execute(&db).await.unwrap();
    migrate(&state, &secret()).await.unwrap();
    let staff = [
        operator("ops.allowed", &secret(), "auditor"),
        operator("ops.legacy", &secret(), "finance"),
    ];
    assert_eq!(
        bootstrap(&state, &staff).await,
        Err(ApiError::new(409, "username_taken"))
    );
    assert_eq!(
        list(&state, "").await.unwrap(),
        json!({"operators":[
            {"account":"ops_admin","username":"admin","profile":"owner","enabled":true,"revision":1}
        ]})
    );
    let role: (String, String, Vec<u8>) = sqlx::query_as(
        "SELECT role,account,password_digest FROM console_accounts WHERE username='ops.legacy'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        role,
        ("customer".to_owned(), "u_legacy".to_owned(), vec![b'y'; 32])
    );
    assert!(
        sqlx::query("UPDATE console_accounts SET role='admin' WHERE account='u_legacy'")
            .execute(&db)
            .await
            .is_err()
    );
    assert!(sqlx::query(
        "UPDATE console_accounts SET operator_profile='auditor' WHERE account='ops_admin'"
    )
    .execute(&db)
    .await
    .is_err());
    remove_schema(&db, name).await;
}

async fn check_invalid_grants(ops: &State, account: &str) {
    use crate::access::set;
    for request in [
        grant("ops_admin", "auditor", 1),
        grant(account, "owner", 1),
        grant(account, "finance", 0),
    ] {
        assert_eq!(
            set(ops, &request).await.err(),
            Some(ApiError::new(422, "invalid_input"))
        );
    }
    let support = grant(account, "support", 1);
    assert_eq!(
        set(ops, &support).await.err(),
        Some(ApiError::new(409, "stale_profile"))
    );
}

#[tokio::test]
async fn operator_revisions_prevent_overwrites_and_invalidate_prior_sessions() {
    use crate::access::{authorize, bootstrap, list, set};
    let (db, name, _slot, _database) = isolated_pool().await;
    let ops = crate::test_state(db.clone(), true);
    let site = crate::test_state(db.clone(), false);
    let owner = secret();
    migrate(&ops, &owner).await.unwrap();
    super::verify_owner(&db, owner).await.unwrap();
    assert_eq!(super::verify_owner(&db, secret()).await, Err(bad_login()));
    let username = "ops.staff";
    let password = secret();
    let staff = [operator(username, &password, "support")];
    let body = form(username, &password);
    assert_eq!(
        login(&site, &body, true).await.err(),
        Some(ApiError::new(409, "username_taken"))
    );
    bootstrap(&ops, &staff).await.unwrap();
    assert_eq!(login(&site, &body, false).await.err(), Some(bad_login()));
    let (actor, token, _) = login(&ops, &body, false).await.unwrap();
    let account = actor.account.as_str();
    assert_eq!(
        list(&ops, "").await.unwrap()["operators"][1],
        json!({"username":username,"account":account,"profile":"support","revision":1,"enabled":true})
    );
    authorize(&ops, &actor, "POST", "/keys/revoke")
        .await
        .unwrap();
    assert!(authorize(&ops, &actor, "POST", "/credits").await.is_err());
    assert!(authorize(&site, &actor, "GET", "/accounts").await.is_err());
    check_invalid_grants(&ops, account).await;
    assert!(verify(&ops, &token, None, true).await.is_ok());
    let first = grant(account, "catalog", 1);
    let second = grant(account, "auditor", 1);
    let (a, b) = tokio::join!(set(&ops, &first), set(&ops, &second));
    let winner = match (a, b) {
        (Ok(result), Err(err)) | (Err(err), Ok(result)) => {
            assert_eq!(err, ApiError::new(409, "stale_profile"));
            result
        }
        _ => panic!("exactly one update must succeed"),
    };
    assert_eq!(winner["revision"], 2);
    assert_eq!(
        verify(&ops, &token, None, true).await.err(),
        Some(expired())
    );
    assert!(authorize(&ops, &actor, "POST", "/keys/revoke")
        .await
        .is_err());
    let (_, token, _) = login(&ops, &body, false).await.unwrap();
    let disabled = set(&ops, &grant(account, "disabled", 2)).await.unwrap();
    assert_eq!(disabled["enabled"], false);
    assert_eq!(disabled["revision"], 3);
    assert_eq!(
        verify(&ops, &token, None, true).await.err(),
        Some(expired())
    );
    assert!(authorize(&ops, &actor, "GET", "/accounts").await.is_err());
    bootstrap(&ops, &staff).await.unwrap();
    assert_eq!(login(&ops, &body, false).await.err(), Some(bad_login()));
    assert_eq!(list(&ops, "").await.unwrap()["operators"][1], disabled);
    set(&ops, &grant(account, "finance", 3)).await.unwrap();
    let (actor, token, _) = login(&ops, &body, false).await.unwrap();
    authorize(&ops, &actor, "POST", "/approvals/confirm")
        .await
        .unwrap();
    bootstrap(&ops, &[]).await.unwrap();
    assert_eq!(
        verify(&ops, &token, None, true).await.err(),
        Some(expired())
    );
    assert_eq!(
        list(&ops, "").await.unwrap()["operators"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        set(&ops, &grant(account, "support", 5)).await.err(),
        Some(ApiError::new(404, "unknown_operator"))
    );
    bootstrap(&ops, &[operator(username, &secret(), "support")])
        .await
        .unwrap();
    let restored = list(&ops, "").await.unwrap();
    let row = &restored["operators"][1];
    assert_eq!(row["profile"], "disabled");
    assert_eq!(row["revision"], 5);
    set(&ops, &grant(account, "auditor", 5)).await.unwrap();
    assert_eq!(login(&ops, &body, false).await.err(), Some(bad_login()));
    remove_schema(&db, name).await;
}

#[tokio::test]
async fn polling_consumes_budget_but_cannot_extend_idle_lifetime() {
    let (db, schema, _slot, _database) = isolated_pool().await;
    let site = crate::test_state(db.clone(), false);
    migrate(&site, &secret()).await.unwrap();
    let (_, body) = customer(&site).await;
    let (_, token, csrf) = login(&site, &body, false).await.unwrap();
    let prior: i64 = sqlx::query_scalar(
        "UPDATE console_sessions SET last_seen=console_now_ms()-900000, window_requests=0 RETURNING last_seen")
        .fetch_one(&db).await.unwrap();
    verify(&site, &token, Some(&csrf), false).await.unwrap();
    let (seen, count): (i64, i32) =
        sqlx::query_as("SELECT last_seen,window_requests FROM console_sessions")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!((seen, count), (prior, 1));
    verify(&site, &token, Some(&csrf), true).await.unwrap();
    let active: i64 = sqlx::query_scalar("SELECT last_seen FROM console_sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(active > prior);
    change(
        &db,
        "UPDATE console_sessions SET last_seen=console_now_ms()-1800000",
    )
    .await;
    assert_eq!(
        verify(&site, &token, Some(&csrf), false).await.err(),
        Some(expired())
    );
    remove_schema(&db, schema).await;
}

#[tokio::test]
async fn the_fifth_concurrent_password_derivation_is_rejected() {
    let _fixtures = HASH_FIXTURES.acquire_many(4).await.unwrap();
    let workers = super::HASH_WORKERS.acquire_many(4).await.unwrap();
    assert_eq!(
        super::derive(secret(), [0; 32]).await.err(),
        Some(limited())
    );
    drop(workers);
    assert_eq!(super::HASH_WORKERS.available_permits(), 4);
}

#[tokio::test]
async fn registration_replay_requires_the_same_subject_and_ready_usd_wallet() {
    let (db, schema, _slot, _database) = isolated_pool().await;
    let mut site = crate::test_state(db.clone(), false);
    let body = serde_json::to_vec(&json!({
        "username":"Replay", "password":secret(), "operation":"open/01"
    }))
    .unwrap();
    assert!(parse(&body).is_err());
    assert_eq!(
        super::register_once(&site, &body).await.err(),
        Some(ApiError::new(403, "forbidden"))
    );
    site.identity_v2 = true;
    migrate(&site, &secret()).await.unwrap();
    sqlx::query("CREATE TABLE balances(account TEXT PRIMARY KEY, currency TEXT NOT NULL)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        super::register_once(&site, &body).await.err(),
        Some(ApiError::new(503, "account_pending"))
    );
    let account: String = sqlx::query_scalar(
        "SELECT account FROM console_accounts WHERE username='replay' AND registration_digest=$1",
    )
    .bind(digest(&SHA256, b"open/01").as_ref())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM console_sessions")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("INSERT INTO balances VALUES($1,'usd')")
        .bind(&account)
        .execute(&db)
        .await
        .unwrap();
    let (actor, token, csrf) = super::register_once(&site, &body).await.unwrap();
    assert_eq!(actor.account, account);
    assert!(verify(&site, &token, Some(&csrf), true).await.is_ok());
    let different = serde_json::to_vec(&json!({
        "username":"Other", "password":secret(), "operation":"open/01"
    }))
    .unwrap();
    assert_eq!(
        super::register_once(&site, &different).await.err(),
        Some(ApiError::new(409, "registration_conflict"))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM console_accounts WHERE role='customer'")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    remove_schema(&db, schema).await;
}

#[tokio::test]
async fn stale_actor_cannot_issue_or_read_a_receipt_after_logout() {
    let (db, schema, _slot, _database) = isolated_pool().await;
    let mut site = crate::test_state(db.clone(), false);
    site.identity_v2 = true;
    migrate(&site, &secret()).await.unwrap();
    crate::bridge::migrate(&db).await.unwrap();
    sqlx::query("CREATE TABLE api_keys(key_id TEXT PRIMARY KEY)")
        .execute(&db)
        .await
        .unwrap();
    crate::identity_v2::migrate(&db).await.unwrap();
    let (_, credentials) = customer(&site).await;
    let (actor, token, _) = login(&site, &credentials, false).await.unwrap();
    let request = br#"{"operation":"once"}"#;
    let key_op = |receipt| crate::identity_v2::keys(&site, &actor, &token, request, receipt);
    assert_eq!(key_op(true).await.unwrap(), json!({"key_id":null}));
    logout(&site, &token).await.unwrap();
    for receipt in [true, false] {
        assert_eq!(
            key_op(receipt).await.err(),
            Some(ApiError::new(403, "forbidden"))
        );
    }
    remove_schema(&db, schema).await;
}

mod roles;
