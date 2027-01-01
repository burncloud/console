use super::*;

#[test]
fn only_accepts_expected_fields_and_object_bodies() {
    assert!(parse::<Empty>(b"{}").is_ok());
    assert!(parse::<Empty>(b"[]").is_err());
    assert!(parse::<Empty>(br#"{"account":"other"}"#).is_err());
    assert!(parse::<Setting>(br#"{"customer_type":"quality","account":"other"}"#).is_err());
    assert!(parse::<Setting>(br#"{"customer_type":"quality","customer_type":"stable"}"#).is_err());
    assert!(parse::<Confirmation>(br#"{"key_id":"a","prefix":"b","account":"other"}"#).is_err());
}

#[test]
fn confirmation_needs_the_exact_lowercase_prefix_and_key_id() {
    let mut key = Confirmation {
        key_id: "1234567abcdef0123456789abcdef012".into(),
        prefix: "1234567a".into(),
    };
    assert!(key.valid());
    for wrong in ["1234567", "1234567ab", "1234567A", "1234567b", ""] {
        key.prefix = wrong.into();
        assert!(!key.valid());
    }
}

async fn isolated_pool() -> (sqlx::PgPool, crate::test_database::Database) {
    let database = crate::test_database::acquire();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET search_path TO pg_temp")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(&database.url)
        .await
        .expect("temporary database");
    (pool, database)
}

async fn reject_invisible_cursors(db: &sqlx::PgPool) {
    for (account, query, reason) in [
        ("b", "cursor=100.4", "cursor from another account"),
        ("a", "cursor=100.5", "valid settlement for b only"),
        (
            "a",
            "cursor=100.4&kind=charge",
            "credit outside the requested kind",
        ),
        ("a", "cursor=99.11&since=100", "outside this period"),
        ("a", "cursor=100.4&until=100", "entry outside upper bound"),
        ("a", "cursor=101.4", "wrong timestamp for a known entry"),
        ("a", "cursor=100.2", "second debit is not a charge"),
        ("a", "cursor=100.7", "released"),
        ("a", "cursor=100.8", "unresolved"),
        ("a", "cursor=100.9", "zero charge"),
        ("a", "cursor=100.99", "unknown entry"),
        ("a", "request_id=old&cursor=100.1", "different request"),
        ("a", "request_id=r&cursor=100.4", "same-named credit"),
        (
            "a",
            "request_id=r&cursor=100.5",
            "same request in another account",
        ),
    ] {
        let error = statement::ledger(db, account, query)
            .await
            .expect_err("reject foreign or invisible cursor");
        assert_eq!(error.status, 400, "{account} {query} ({reason})");
    }
}

async fn verify_request_lookup(db: &sqlx::PgPool) {
    for (account, amount, input, version) in [("a", "500", "10", "v1"), ("b", "999", "20", "v2")] {
        let totals = statement::usage(db, account, "request_id=r").await.unwrap();
        let page = statement::ledger(db, account, "request_id=%72&limit=1")
            .await
            .unwrap();
        assert_eq!(totals["requests"], 1);
        assert_eq!(totals["amount"], amount);
        assert_eq!(totals["input_tokens"], input);
        assert_eq!(page["entries"].as_array().unwrap().len(), 1);
        assert_eq!(page["next_cursor"], json!(null));
        let row = &page["entries"][0];
        assert_eq!(row["kind"], "charge");
        assert_eq!(row["amount"], amount);
        assert_eq!(row["input_tokens"], input);
        assert_eq!(row["basis"]["version"], version);
    }
    let after = statement::ledger(db, "a", "request_id=r&cursor=100.1")
        .await
        .unwrap();
    assert_eq!(after["entries"], json!([]));
    for (account, query) in [
        ("a", "request_id=r&until=100"),
        ("b", "request_id=old"),
        ("a", "request_id=pending"),
        ("a", "request_id=released"),
        ("a", "request_id=r%26kind%3Dcredit"),
        ("a", "request_id=%25"),
    ] {
        assert_eq!(
            statement::ledger(db, account, query).await.unwrap()["entries"],
            json!([])
        );
        assert_eq!(
            statement::usage(db, account, query).await.unwrap()["requests"],
            0
        );
    }
}

#[tokio::test]
async fn settled_charges_and_credits_are_distinct_and_scoped_to_the_account() {
    let (db, _database) = isolated_pool().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE balances(account text, currency text, available bigint, held bigint, deposited bigint);
         INSERT INTO balances VALUES ('a','usd',-80,90,100),('a','cny',9,9,9),('b','usd',10,20,30);
         CREATE TEMP TABLE holds(account text, request text, hold_key text, state text);
         INSERT INTO holds VALUES ('a','r','k','settled'),('b','r','k','settled'),
           ('a','old','k','settled'),('a','released','k','released'),('a','pending','k','open'),
           ('a','free','k','settled');
         CREATE TEMP TABLE entries(id bigint,at bigint,account_id text,account_kind text,direction text,
            reference text,reference_kind text,entry_key text,amount bigint,currency text,basis_id bigint);
         INSERT INTO entries VALUES
           (1,100,'a','held','debit','r','request','k',500,'usd',42),
           (2,100,'a','held','debit','r','request','k',70,'usd',NULL),
           (3,100,'a','available','credit','r','request','k',70,'usd',NULL),
           (4,100,'a','available','credit','r','credit',NULL,800,'usd',NULL),
           (5,100,'b','held','debit','r','request','k',999,'usd',43),
           (6,100,'b','available','credit','r','credit',NULL,777,'usd',NULL),
           (7,100,'a','held','debit','released','request','k',50,'usd',NULL),
           (8,100,'a','held','debit','pending','request','k',51,'usd',NULL),
           (9,100,'a','held','debit','free','request','k',52,'usd',NULL),
           (10,100,'a','available','credit','free','request','k',52,'usd',NULL),
           (11,99,'a','held','debit','old','request','k',9223372036854775807,'usd',NULL);
         CREATE TEMP TABLE settlement_bases(id bigint,model text,channel text,price_version text,
             customer text,at bigint,selling_input bigint,selling_cached_input bigint,selling_output bigint,
             selling_input_currency text,selling_cached_input_currency text,selling_output_currency text,
             cost_input bigint);
         INSERT INTO settlement_bases VALUES
           (42,'model-a','provider-a','v1','stable',87,25000000,0,25000000,'usd','usd','usd',100),
           (43,'model-b','provider-b','v2','quality',90,12000000,5,20000000,'usd','usd','usd',200);
         CREATE TEMP TABLE relay_attempts(account text,request text,trace bigint);
         CREATE TEMP TABLE relay_bpe_estimates(trace bigint);
         INSERT INTO relay_attempts VALUES ('a','r',1),('b','r',2);
         INSERT INTO relay_bpe_estimates VALUES (2);
         CREATE TEMP TABLE relay_console_usage(account text, request text, input_tokens bigint,
              cached_input_tokens bigint, output_tokens bigint);
         INSERT INTO relay_console_usage VALUES ('a','r',10,3,7),('b','r',20,6,14);"
    ).execute(&db).await.expect("ledger fixture");
    assert_eq!(
        statement::balance(&db, "a").await.expect("balance"),
        json!({"available":"-80","held":"90","deposited":"100"})
    );
    let summary = statement::usage(&db, "a", "since=100&until=101")
        .await
        .expect("usage");
    assert_eq!(
        summary,
        json!({"amount":"500","requests":1,"unknown_requests":0,"estimated_requests":0,
        "input_tokens":"10","cached_input_tokens":"3","output_tokens":"7"})
    );
    let all = statement::usage(&db, "a", "").await.expect("usage");
    assert_eq!(all["amount"], "9223372036854776307");
    assert_eq!(all["unknown_requests"], 1);
    assert_eq!(all["estimated_requests"], 0);
    let before = statement::usage(&db, "a", "until=100")
        .await
        .expect("exclusive until");
    assert_eq!(before["requests"], 1);
    assert_eq!(before["input_tokens"], "0");
    let first = statement::ledger(&db, "a", "limit=1").await.expect("first");
    assert_eq!(first["next_cursor"], "100.4");
    assert_eq!(first["entries"][0]["kind"], "credit");
    assert_eq!(first["entries"][0]["status"], "posted");
    assert_eq!(first["entries"][0]["basis"], json!(null));
    assert_eq!(first["entries"][0]["input_tokens"], json!(null));
    reject_invisible_cursors(&db).await;
    verify_request_lookup(&db).await;
    let end = statement::ledger(&db, "a", "cursor=100.4&kind=credit")
        .await
        .expect("valid cursor at the end of the filtered ledger");
    assert_eq!(end["entries"], json!([]));
    let second = statement::ledger(&db, "a", "limit=1&cursor=100.4")
        .await
        .expect("second");
    assert_eq!(second["next_cursor"], "100.1");
    assert_eq!(
        second["entries"][0],
        json!({
            "at":100,"reference":"r","kind":"charge","amount":"500","model":"model-a",
            "input_tokens":"10","cached_input_tokens":"3","output_tokens":"7","status":"settled","estimated":false,
            "basis":{"channel":"provider-a","version":"v1","customer_type":"stable","at":87,
                "input":"25000000","cached_input":"25000000","output":"25000000","cached_fallback":true}
        })
    );
    let third = statement::ledger(&db, "a", "cursor=100.1")
        .await
        .expect("third");
    assert_eq!(third["next_cursor"], json!(null));
    assert_eq!(third["entries"][0]["input_tokens"], json!(null));
    for (kind, len) in [("credit", 1), ("charge", 2), ("all", 3)] {
        let page = statement::ledger(&db, "a", &format!("kind={kind}"))
            .await
            .expect("filter");
        assert_eq!(page["entries"].as_array().expect("entries").len(), len);
    }
}

#[tokio::test]
async fn only_valid_effective_selling_prices_for_listed_channels_are_public() {
    let (db, _database) = isolated_pool().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE catalog(model text,channel text,status text);
         INSERT INTO catalog VALUES ('m','a','listed'),('m','b','delisted'),('m','c','listed'),
           ('other','d','listed'),('bad','x','listed'),('mixed','y','listed');
         CREATE TEMP TABLE catalog_feed_names(channel text,model text);
         CREATE TEMP TABLE catalog_feed_channels(channel text);
         CREATE TEMP TABLE selling_price_versions(model text, channel text, input_minor bigint,
            cached_input_minor bigint, output_minor bigint, effective_at bigint, input_currency text);
         INSERT INTO selling_price_versions VALUES
           ('m','a',50,20,60,1,'USD'),('m','a',51,0,62,2,'USD'),
           ('m','a',100,45,75,9223372036854775807,'USD'),('m','b',30,10,20,1,'USD'),
           ('m','c',35,10,70,1,'USD'),('m','c',45,10,80,2,'CNY'),
           ('other','d',10,11,40,1,'USD'),('bad','x',20,-1,60,2,'USD'),('mixed','y',20,5,60,2,'USD');
         ALTER TABLE selling_price_versions ADD COLUMN cached_input_currency text DEFAULT 'USD';
         ALTER TABLE selling_price_versions ADD COLUMN output_currency text DEFAULT 'USD';
         UPDATE selling_price_versions SET output_currency='CNY' WHERE model='mixed';"
    ).execute(&db).await.expect("price fixture");
    assert_eq!(
        public_catalog(&db).await.expect("catalog"),
        json!({"prices":[{"model":"m","input":"51","cached_input":"51","output":"62"}]})
    );
    assert_eq!(
        prices(&db, "alice", &db).await.expect("prices"),
        json!({"prices":[{
            "model":"m","channel":"a","input":"51","cached_input":"51","output":"62",
            "effective_at":2,"cached_fallback":true
        }]})
    );
    sqlx::raw_sql(r#"
        ALTER TABLE catalog_feed_names ADD COLUMN upstream text;
        CREATE TEMP TABLE relay_local_grants(model text PRIMARY KEY,binding jsonb,revoked boolean,expires_at timestamptz);
        CREATE TEMP TABLE relay_local_customers(model text,account text,revision bigint,expires_at timestamptz,revoked boolean);
        INSERT INTO catalog VALUES ('m','foreign','listed');
        INSERT INTO selling_price_versions VALUES ('m','foreign',1,0,2,1,'USD','USD','USD');
        INSERT INTO relay_local_grants VALUES ('m','{"model":"m","channel":"a","alias":"internal","identity":{"region":"sg","revision":4,"gpu":"hidden"}}',false,now()+interval '5 min');
        INSERT INTO relay_local_customers VALUES ('m','alice',4,now()+interval '5 min',false),('m','bob',3,now()+interval '5 min',false);
    "#).execute(&db).await.unwrap();
    assert_eq!(public_catalog(&db).await.unwrap()["prices"], json!([]));
    sqlx::query("CREATE TEMP TABLE relay_local_ready(model text,binding jsonb)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public_catalog(&db).await.unwrap()["prices"], json!([]));
    sqlx::query("INSERT INTO relay_local_ready SELECT model,binding FROM relay_local_grants")
        .execute(&db)
        .await
        .unwrap();
    let (identity, _identity_db) = isolated_pool().await;
    assert_eq!(public_catalog(&db).await.unwrap()["prices"], json!([]));
    check_personal(&db, &identity, "alice", false).await;
    sqlx::query("CREATE TEMP TABLE relay_prepaid_limits(account text, scope_key text, PRIMARY KEY(account,scope_key))")
        .execute(&db).await.unwrap();
    check_policies(&db, &identity).await;
    sqlx::query("UPDATE relay_local_grants SET revoked=true")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(public_catalog(&db).await.unwrap()["prices"], json!([]));
}

async fn check_personal(db: &sqlx::PgPool, identity: &sqlx::PgPool, account: &str, visible: bool) {
    let list = site_catalog(db, Some((account, identity))).await.unwrap();
    let price = prices(db, account, identity).await.unwrap();
    if visible {
        assert_eq!(
            list,
            json!({"prices":[{"model":"m","input":"51","cached_input":"51","output":"62","processing_region":"sg"}]})
        );
        assert_eq!(
            price,
            json!({"prices":[{"model":"m","channel":"a","input":"51","cached_input":"51","output":"62",
            "effective_at":2,"cached_fallback":true}]})
        );
    } else {
        assert_eq!(list, json!({"prices":[]}));
        assert_eq!(price, json!({"prices":[]}));
    }
}

async fn check_policies(db: &sqlx::PgPool, identity: &sqlx::PgPool) {
    let public = public_catalog(db).await.unwrap();
    assert_eq!(
        public,
        json!({"prices":[{"model":"m","input":"51","cached_input":"51","output":"62","processing_region":"sg"}]})
    );
    check_personal(db, identity, "alice", false).await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE api_keys(account text,key_id text PRIMARY KEY,status text);
        INSERT INTO api_keys VALUES ('alice','personal','active'),('alice','second','disabled'),
            ('bob','other','active');",
    )
    .execute(identity)
    .await
    .unwrap();
    sqlx::query("INSERT INTO relay_prepaid_limits VALUES ('alice',''),('bob',''),('bob','*')")
        .execute(db)
        .await
        .unwrap();
    check_personal(db, identity, "alice", false).await;
    check_personal(db, identity, "bob", false).await;
    sqlx::query("INSERT INTO relay_prepaid_limits VALUES ('alice','other'),('alice','second')")
        .execute(db)
        .await
        .unwrap();
    check_personal(db, identity, "alice", false).await;
    sqlx::query("INSERT INTO relay_prepaid_limits VALUES ('alice','personal')")
        .execute(db)
        .await
        .unwrap();
    check_personal(db, identity, "alice", true).await;
    sqlx::query("UPDATE api_keys SET status='revoked' WHERE key_id='personal'")
        .execute(identity)
        .await
        .unwrap();
    check_personal(db, identity, "alice", false).await;
    sqlx::query("UPDATE api_keys SET status='active' WHERE key_id='second'")
        .execute(identity)
        .await
        .unwrap();
    check_personal(db, identity, "alice", true).await;
    sqlx::query("UPDATE api_keys SET status='disabled' WHERE key_id='second'")
        .execute(identity)
        .await
        .unwrap();
    check_personal(db, identity, "alice", false).await;
    sqlx::query("INSERT INTO relay_prepaid_limits VALUES ('alice','*')")
        .execute(db)
        .await
        .unwrap();
    check_personal(db, identity, "alice", true).await;
    sqlx::query("UPDATE relay_prepaid_limits SET scope_key='expired' WHERE account='alice' AND scope_key=''")
        .execute(db).await.unwrap();
    check_personal(db, identity, "alice", false).await;
    assert_eq!(public_catalog(db).await.unwrap(), public);
    sqlx::raw_sql("INSERT INTO catalog VALUES ('ordinary','standard','listed');
        INSERT INTO selling_price_versions VALUES ('ordinary','standard',10,1,20,1,'USD','USD','USD');")
        .execute(db).await.unwrap();
    let ordinary = site_catalog(db, Some(("alice", identity))).await.unwrap();
    assert_eq!(
        ordinary,
        json!({"prices":[{"model":"ordinary","input":"10","cached_input":"1","output":"20"}]})
    );
    sqlx::query("UPDATE catalog SET status='delisted' WHERE model='ordinary'")
        .execute(db)
        .await
        .unwrap();
}

#[tokio::test]
async fn restricted_requests_fail_before_relay_mutation() {
    let (db, _database) = isolated_pool().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE console_accounts(account text, role text, enabled boolean);
         INSERT INTO console_accounts VALUES ('alice','customer',false);
         CREATE TEMP TABLE api_keys(account text, key_id text, prefix text, status text,
             created_at bigint, hash text);
         INSERT INTO api_keys VALUES
           ('alice','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','aaaaaaaa','active',12,'private'),
           ('bob','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb','bbbbbbbb','active',13,'private');",
    )
    .execute(&db)
    .await
    .expect("keys fixture");
    let actor = Actor {
        account: "alice".into(),
        username: "alice".into(),
        role: "customer".into(),
    };
    let mut state = crate::test_state(db, false);
    assert_eq!(
        dispatch(&state, &actor, "GET", "/keys", "", b"")
            .await
            .expect("keys"),
        json!({"keys":[{"key_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","prefix":"aaaaaaaa",
            "status":"active","created_at":12}],"has_next":false})
    );
    let other = br#"{"key_id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","prefix":"bbbbbbbb"}"#;
    for path in ["/keys/revoke", "/keys/disable"] {
        assert_eq!(
            dispatch(&state, &actor, "POST", path, "", other).await,
            Err(ApiError::new(404, "unknown_key"))
        );
    }
    for (method, path, query, body) in [
        ("GET", "/keys", "account=bob", ""),
        ("GET", "/keys", "", "{}"),
        ("POST", "/keys", "", r#"{"account":"bob"}"#),
        (
            "PUT",
            "/settings/customer-type",
            "",
            r#"{"customer_type":"admin"}"#,
        ),
        (
            "POST",
            "/keys/revoke",
            "",
            r#"{"key_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","prefix":"bbbbbbbb"}"#,
        ),
    ] {
        assert_eq!(
            dispatch(&state, &actor, method, path, query, body.as_bytes()).await,
            Err(invalid())
        );
    }
    assert_eq!(
        dispatch(&state, &actor, "POST", "/keys", "", b"{}").await,
        Err(ApiError::new(403, "forbidden"))
    );
    state.ops = true;
    assert_eq!(
        dispatch(&state, &actor, "GET", "/keys", "", b"").await,
        Err(ApiError::new(403, "forbidden"))
    );
}

#[tokio::test]
async fn keys_are_bounded_and_page_ties_are_deterministic() {
    let (db, _database) = isolated_pool().await;
    sqlx::raw_sql(
        "CREATE TEMP TABLE api_keys (account text,key_id text,prefix text,status text,created_at bigint);
         INSERT INTO api_keys SELECT 'a', lpad(n::text,3,'0'), 'test', 'active',18 FROM generate_series(1,52) n;
         INSERT INTO api_keys VALUES('b','099','other','active',19);"
    ).execute(&db).await.unwrap();
    let page = list_keys(&db, "a", "").await.unwrap();
    assert_eq!(page["keys"].as_array().unwrap().len(), 50);
    assert_eq!(page["keys"][0]["key_id"], "052");
    assert_eq!(page["has_next"], true);
    let page = list_keys(&db, "a", "page=1").await.unwrap();
    assert_eq!(page["keys"].as_array().unwrap().len(), 2);
    assert_eq!(page["keys"][0]["key_id"], "002");
    assert_eq!(page["has_next"], false);
    for invalid in [
        "page=1&account=b",
        "page=1&page=2",
        "page=-1",
        "page=",
        "page=+1",
    ] {
        assert!(list_keys(&db, "a", invalid).await.is_err());
    }
}
