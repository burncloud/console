use super::*;

pub(super) async fn register(db: &PgPool, device: &Ed25519KeyPair) {
    sqlx::query(
        "INSERT INTO console_receive_devices(account,device,device_key,issuer_origin,epoch)
         VALUES ('alice','device-a',$1,'https://localhost:9000',7)",
    )
    .bind(device.public_key().as_ref())
    .execute(db)
    .await
    .unwrap();
}

pub(super) fn verified(request: &Value, id: &str) -> String {
    let tables = [0, 1, 2].map(|i| format!("sha256:{i:064x}"));
    hash(&json!([
        "burncloud/d12/verified/v1",
        request["task"],
        request["binding"],
        request["generation"],
        id,
        plan::FILES,
        request["resources"],
        tables,
        [true, true, true]
    ]))
}

fn prepared(request: &Value, id: &str) -> Value {
    let mut ready = request.clone();
    ready["activation_id"] = json!(id);
    ready["verified_receipt_digest"] = json!(verified(&ready, id));
    ready["local_consent"] = json!("publish_verified");
    ready
}

#[tokio::test]
async fn confirmation_alone_never_enrols_or_activates_a_device() {
    let (state, _cluster) = setup().await;
    let _guard = SOURCE.lock().await;
    let db = &state.db;
    let device = key();
    let unregistered = confirmed(db, &device, 30).await;
    register(db, &device).await;
    let wrong_key = confirmed(db, &key(), 31).await;
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM console_receive_assignments WHERE task IN ($1,$2)",
    )
    .bind(unregistered)
    .bind(wrong_key)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let request = task(db, &device, 32).await;
    assert!(browser(&state, &request, true, "activate").await.is_err());
    for value in [Value::Null, json!("publish_verified"), json!("share")] {
        let mut bad = request.clone();
        bad["local_consent"] = value;
        assert!(call(&state, &device, "authorize", &bad).await.is_err());
    }
    let mut wrong = crate::test_state(db.clone(), false);
    wrong.origin = "https://wrong.invalid".into();
    let (body, sig) = signed(&wrong, &device, "authorize", &request);
    let nonce = serde_json::from_slice::<Value>(&body).unwrap()["nonce"]
        .as_str()
        .unwrap()
        .to_owned();
    let consumed = || async {
        sqlx::query_scalar::<_,bool>(
           "SELECT EXISTS(SELECT FROM console_receive_nonces WHERE task=$1 AND nonce=decode($2,'hex'))"
        )
        .bind(request["task"].as_i64().unwrap()).bind(&nonce).fetch_one(db).await.unwrap()
    };
    assert_eq!(
        dispatch(db, &state.origin, "authorize", &sig, &body)
            .await
            .err(),
        Some(denied())
    );
    assert!(!consumed().await);
    assert_eq!(
        dispatch(db, &wrong.origin, "authorize", &sig, &body)
            .await
            .err(),
        Some(denied())
    );
    assert!(consumed().await);
    assert_eq!(fixture::count(), 0);
    call(&state, &device, "authorize", &request).await.unwrap();
    sqlx::query("DELETE FROM console_receive_devices")
        .execute(db)
        .await
        .unwrap();
    register(db, &device).await;
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
    assert!(call(&state, &device, "authorize", &request).await.is_err());
}

#[tokio::test]
async fn retry_is_one_live_decision_bound_to_the_complete_receipt() {
    let (state, cluster) = setup().await;
    let _guard = SOURCE.lock().await;
    let db = &state.db;
    let device = key();
    register(db, &device).await;
    let mut q = task(db, &device, 40).await;
    call(&state, &device, "authorize", &q).await.unwrap();
    q["generation"] = json!(1);
    let ready = prepared(&q, &"1".repeat(64));
    for (field, bad) in [
        ("activation_id", Value::Null),
        ("activation_id", json!("0".repeat(64))),
        ("verified_receipt_digest", Value::Null),
        ("verified_receipt_digest", json!("wrong")),
        ("local_consent", Value::Null),
        ("local_consent", json!("receive_only")),
    ] {
        let mut changed = ready.clone();
        changed[field] = bad;
        assert!(call(&state, &device, "activate", &changed).await.is_err());
    }
    for index in 0..3 {
        let mut partial = q.clone();
        partial["resources"].as_array_mut().unwrap().remove(index);
        let mut changed = ready.clone();
        changed["verified_receipt_digest"] = json!(verified(&partial, &"1".repeat(64)));
        assert!(call(&state, &device, "activate", &changed).await.is_err());
    }
    let wire = signed(&state, &device, "activate", &ready);
    let first = send(&state, "activate", &wire).await.unwrap();
    assert_eq!(send(&state, "activate", &wire).await.err(), Some(denied()));
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(db)
        .await
        .unwrap();
    let another = crate::session::tests::schema_pool(&cluster.url, schema).await;
    let second = crate::test_state(another, false);
    let (a, b) = tokio::join!(
        call(&second, &device, "activate", &ready),
        call(&state, &device, "activate", &ready)
    );
    for response in [a.unwrap(), b.unwrap()] {
        for field in [
            "publish",
            "status",
            "activation_id",
            "verified_receipt_digest",
            "activated_at_ms",
            "expires_at_ms",
        ] {
            assert_eq!(response[field], first[field]);
        }
        assert_ne!(response["nonce"], first["nonce"]);
        assert_eq!(response["publish"], true);
        assert!(response["activated_at_ms"].is_i64());
        assert_eq!(
            response["verified_receipt_digest"],
            ready["verified_receipt_digest"]
        );
    }
    assert!(
        call(&state, &device, "activate", &prepared(&q, &"2".repeat(64)))
            .await
            .is_err()
    );
    let mut tampered = ready.clone();
    tampered["verified_receipt_digest"] = json!("unverified");
    assert!(call(&state, &device, "activate", &tampered).await.is_err());
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM console_receive_events WHERE action='activate'")
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(events, 1);
    call(&state, &device, "revoke", &q).await.unwrap();
    assert!(call(&second, &device, "activate", &ready).await.is_err());
    let mut expiring = task(db, &device, 41).await;
    call(&state, &device, "authorize", &expiring).await.unwrap();
    expiring["generation"] = json!(1);
    let last = prepared(&expiring, &"3".repeat(64));
    call(&state, &device, "activate", &last).await.unwrap();
    let task = expiring["task"].as_i64().unwrap();
    sqlx::query("UPDATE console_receive_assignments SET until_ms=1 WHERE task=$1")
        .bind(task)
        .execute(db)
        .await
        .unwrap();
    assert!(call(&second, &device, "activate", &last).await.is_err());
    retire_after_unlock(db, task).await;
}

async fn retire_after_unlock(db: &PgPool, task: i64) {
    let mut locked = db.begin().await.unwrap();
    let pending: i32 = sqlx::query_scalar(
        "SELECT cardinality(ids) FROM console_receive_assignments
         WHERE task=$1 AND until_ms=1 FOR UPDATE",
    )
    .bind(task)
    .fetch_one(&mut *locked)
    .await
    .unwrap();
    assert_eq!(pending, 3);
    assert!(!retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 3);
    locked.commit().await.unwrap();
    assert!(retirement::step(db).await.unwrap());
    assert_eq!(fixture::count(), 0);
}
