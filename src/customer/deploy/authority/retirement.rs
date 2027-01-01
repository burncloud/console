//! Enrol only from trusted inventory. Retire stale or cancelled grants without a connected device.
use super::{ApiError, Lease, PgConnection, PgPool, Row, LOCK};
use std::time::Duration;

pub(crate) const SCHEMA: &str = "
ALTER TABLE console_receive_assignments
 ADD COLUMN IF NOT EXISTS registered BOOLEAN NOT NULL DEFAULT false,
 ADD COLUMN IF NOT EXISTS activation_id TEXT,
 ADD COLUMN IF NOT EXISTS verified_receipt_digest TEXT,
 ADD COLUMN IF NOT EXISTS piece_tables TEXT[] CHECK(cardinality(piece_tables)=3),
 ADD COLUMN IF NOT EXISTS retry_at TIMESTAMPTZ NOT NULL DEFAULT '-infinity';
CREATE TABLE IF NOT EXISTS console_receive_devices (
 account TEXT NOT NULL REFERENCES console_accounts(account),
 device TEXT NOT NULL, device_key BYTEA NOT NULL CHECK(octet_length(device_key)=32),
 issuer_origin TEXT NOT NULL CHECK(issuer_origin LIKE 'https://%'),
 epoch BIGINT NOT NULL CHECK(epoch>0), PRIMARY KEY(account,device)
);
CREATE OR REPLACE FUNCTION console_receive_unregister() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
BEGIN
 UPDATE console_receive_assignments r SET approved=false FROM console_local_tasks t
 WHERE r.task=t.task AND t.account=OLD.account AND (t.snapshot::jsonb->>'device')=OLD.device AND r.approved;
 RETURN OLD;
END $$;
CREATE OR REPLACE TRIGGER console_receive_unregister_device AFTER UPDATE OR DELETE ON console_receive_devices
 FOR EACH ROW EXECUTE FUNCTION console_receive_unregister();
CREATE TABLE IF NOT EXISTS console_receive_heads (
 account TEXT NOT NULL, device TEXT NOT NULL, epoch BIGINT NOT NULL, deployment BIGINT NOT NULL,
 PRIMARY KEY(account,device)
);
CREATE OR REPLACE FUNCTION console_receive_enrol() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
DECLARE o console_local_offers%ROWTYPE;
BEGIN
 SELECT * INTO STRICT o FROM console_local_offers
 WHERE intent=NEW.intent AND account=NEW.account FOR UPDATE;
 IF NOT o.receive_approved THEN RETURN NEW; END IF;
 IF NOT EXISTS (SELECT FROM console_receive_devices
    WHERE account=o.account AND device=o.device AND device_key=o.receive_key AND epoch=o.assignment_epoch FOR SHARE)
 THEN RETURN NEW; END IF;
 IF o.revoked OR o.expires_at<=clock_timestamp() OR o.device IS DISTINCT FROM (NEW.snapshot::jsonb->>'device')
    OR NOT EXISTS (SELECT FROM console_accounts WHERE account=o.account AND enabled AND role='customer' FOR SHARE)
 THEN RAISE EXCEPTION 'receive unavailable'; END IF;
 INSERT INTO console_receive_heads AS h VALUES(o.account,o.device,o.assignment_epoch,o.deployment_generation)
 ON CONFLICT(account,device) DO UPDATE SET epoch=excluded.epoch,deployment=excluded.deployment
 WHERE (excluded.epoch,excluded.deployment)>(h.epoch,h.deployment);
 IF NOT FOUND THEN RAISE EXCEPTION 'stale receive assignment'; END IF;
 UPDATE console_receive_assignments r SET approved=false FROM console_local_tasks t
 WHERE r.task=t.task AND t.account=o.account AND (t.snapshot::jsonb->>'device')=o.device AND r.approved;
 INSERT INTO console_receive_assignments(task,device_key,epoch,deployment,roots,nodes,approved,registered)
 VALUES(NEW.task,o.receive_key,o.assignment_epoch,o.deployment_generation,o.seed_roots,o.seed_nodes,true,true);
 RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER console_receive_enrol_task AFTER INSERT ON console_local_tasks
 FOR EACH ROW EXECUTE FUNCTION console_receive_enrol();

CREATE OR REPLACE FUNCTION console_receive_fence() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
BEGIN
 IF TG_TABLE_NAME='console_receive_assignments' THEN
    IF NEW.registered IS DISTINCT FROM OLD.registered
       OR (OLD.activated_at IS NOT NULL AND (OLD.activation_id,OLD.verified_receipt_digest,OLD.activated_at)
           IS DISTINCT FROM (NEW.activation_id,NEW.verified_receipt_digest,NEW.activated_at))
       OR (NEW.task,NEW.device_key,NEW.epoch,NEW.deployment,NEW.roots,NEW.nodes)
       IS DISTINCT FROM (OLD.task,OLD.device_key,OLD.epoch,OLD.deployment,OLD.roots,OLD.nodes)
       OR (OLD.piece_tables IS NOT NULL AND NEW.piece_tables IS DISTINCT FROM OLD.piece_tables)
       OR NEW.generation<OLD.generation OR (OLD.binding IS NOT NULL AND NEW.binding IS DISTINCT FROM OLD.binding)
    THEN RAISE EXCEPTION 'immutable receive assignment'; END IF;
    IF OLD.revoked_at IS NOT NULL OR (OLD.approved AND NOT NEW.approved) THEN
       NEW.revoked_at=coalesce(OLD.revoked_at,clock_timestamp());
       NEW.approved=false;
    END IF;
 ELSIF TG_TABLE_NAME='console_accounts' THEN
    UPDATE console_receive_assignments r SET approved=false FROM console_local_tasks t
    WHERE r.task=t.task AND t.account=OLD.account AND r.approved;
 ELSE
    UPDATE console_receive_assignments r SET approved=false FROM console_local_tasks t
    WHERE r.task=t.task AND t.intent=OLD.intent AND r.approved;
 END IF;
 RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER console_receive_guard BEFORE UPDATE ON console_receive_assignments
 FOR EACH ROW EXECUTE FUNCTION console_receive_fence();
UPDATE console_receive_assignments SET approved=false WHERE NOT registered AND approved;
CREATE OR REPLACE TRIGGER console_receive_disable AFTER UPDATE OF enabled,role ON console_accounts
 FOR EACH ROW WHEN (NOT NEW.enabled OR NEW.role<>'customer') EXECUTE FUNCTION console_receive_fence();
CREATE OR REPLACE TRIGGER console_receive_withdraw AFTER UPDATE ON console_local_offers
 FOR EACH ROW WHEN (OLD.* IS DISTINCT FROM NEW.*) EXECUTE FUNCTION console_receive_fence();
CREATE INDEX IF NOT EXISTS console_receive_pending ON console_receive_assignments(until_ms)
 WHERE cardinality(ids)>0;";

pub(super) async fn revoke(c: &mut PgConnection, task: i64, lease: &Lease) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE console_receive_assignments
         SET revoked_at=coalesce(revoked_at,clock_timestamp()),approved=false WHERE task=$1",
    )
    .bind(task)
    .execute(&mut *c)
    .await?;
    lease.event(c, task, "revoke").await
}

pub(super) async fn recover(db: &PgPool, task: i64) -> Result<(), ApiError> {
    let mut tx = db.begin().await?;
    let row = sqlx::query(LOCK).bind(task).fetch_one(&mut *tx).await?;
    let lease = Lease::read(&row)?;
    let cleared = super::journal::drain(&mut tx, task, &lease).await?;
    if !row.try_get::<bool, _>("terminal")? || lease.ids.is_empty() {
        tx.commit().await?;
        return if cleared {
            Ok(())
        } else {
            Err(super::unavailable())
        };
    }
    let done = lease.seeds.revoke(&lease.ids, false).await;
    sqlx::query(
        "UPDATE console_receive_assignments SET ids=CASE WHEN $2 THEN '{}'::text[] ELSE ids END,
 retry_at=clock_timestamp()+interval '1 second' WHERE task=$1",
    )
    .bind(task)
    .bind(done)
    .execute(&mut *tx)
    .await?;
    lease
        .event(&mut tx, task, if done { "recovered" } else { "pending" })
        .await?;
    tx.commit().await?;
    if done && cleared {
        Ok(())
    } else {
        Err(super::unavailable())
    }
}

pub(super) async fn step(db: &PgPool) -> Result<bool, ApiError> {
    let cleaned = super::journal::step(db).await?;
    let mut tx = db.begin().await?;
    let next: Option<i64> = sqlx::query_scalar(
        "SELECT task FROM console_receive_assignments
 WHERE cardinality(ids)>0 AND retry_at<=clock_timestamp()
 AND (revoked_at IS NOT NULL OR until_ms<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 ORDER BY retry_at,revoked_at NULLS LAST,until_ms,task LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(task) = next else {
        return Ok(cleaned);
    };
    let row = sqlx::query(LOCK).bind(task).fetch_one(&mut *tx).await?;
    let lease = Lease::read(&row)?;
    if !row.try_get::<bool, _>("terminal")? && lease.expire(&mut tx, task).await? {
        tx.commit().await?;
    } else {
        revoke(&mut tx, task, &lease).await?;
        tx.commit().await?;
        recover(db, task).await?;
    }
    Ok(true)
}

pub(crate) async fn monitor(db: &PgPool) {
    loop {
        if !matches!(step(db).await, Ok(true)) {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancellation {
    task: i64,
}

pub(crate) async fn cancel(db: &PgPool, account: &str, body: &[u8]) -> crate::ApiResult {
    let Cancellation { task } = super::parse(body)?;
    let mut tx = db.begin().await?;
    let row = sqlx::query(LOCK)
        .bind(task)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(super::denied)?;
    if row.try_get::<&str, _>("account")? != account || !row.try_get::<bool, _>("active_account")? {
        return Err(super::denied());
    }
    revoke(&mut tx, task, &Lease::read(&row)?).await?;
    tx.commit().await?;
    recover(db, task).await?;
    Ok(serde_json::json!({"task":task,"revoked":true}))
}
