//! Device-authenticated, receive-only authority for an already confirmed deployment.
use super::{invalid, parse, plan, snapshot, valid_hex};
use crate::{ApiError, ApiResult};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest::{digest, SHA256},
    signature::{UnparsedPublicKey, ED25519},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use source::Seeds;
use sqlx::{postgres::PgRow, PgConnection, PgPool, Row};
mod journal;
pub(crate) mod retirement;
mod source;
#[cfg(test)]
mod tests;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS console_receive_assignments (
 task BIGINT PRIMARY KEY REFERENCES console_local_tasks(task),
 device_key BYTEA NOT NULL CHECK(octet_length(device_key)=32),
 epoch BIGINT NOT NULL CHECK(epoch>0), deployment BIGINT NOT NULL CHECK(deployment>0),
 roots TEXT[] NOT NULL CHECK(cardinality(roots)=2),
 nodes TEXT[] NOT NULL CHECK(cardinality(nodes)=2),
 approved BOOLEAN NOT NULL DEFAULT false,
 binding TEXT, generation BIGINT NOT NULL DEFAULT 0 CHECK(generation BETWEEN 0 AND 32),
 until_ms BIGINT NOT NULL DEFAULT 0, ids TEXT[] NOT NULL DEFAULT '{}',
 used TEXT[] NOT NULL DEFAULT '{}', activated_at TIMESTAMPTZ, revoked_at TIMESTAMPTZ
);
CREATE TABLE IF NOT EXISTS console_receive_nonces (
 task BIGINT NOT NULL, nonce BYTEA NOT NULL, PRIMARY KEY(task,nonce)
);
CREATE TABLE IF NOT EXISTS console_receive_orphans (
 task BIGINT NOT NULL, model BOOLEAN NOT NULL, ids TEXT[] NOT NULL,
 retry_at TIMESTAMPTZ NOT NULL DEFAULT '-infinity', PRIMARY KEY(task,model)
);
CREATE TABLE IF NOT EXISTS console_receive_events (
 task BIGINT NOT NULL REFERENCES console_receive_assignments(task),
 generation BIGINT NOT NULL, action TEXT NOT NULL, at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
 until_ms BIGINT NOT NULL, PRIMARY KEY(task,generation,action)
);";

fn denied() -> ApiError {
    ApiError::new(403, "receive_denied")
}
fn conflict() -> ApiError {
    ApiError::new(409, "receive_conflict")
}
fn unavailable() -> ApiError {
    ApiError::new(503, "source_unavailable")
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Resource {
    digest: String,
    bytes: i64,
    legacy_only: bool,
    source_version: String,
}
fn resources() -> [Resource; 3] {
    std::array::from_fn(|i| {
        let (_, bytes, hash) = plan::FILES[i];
        Resource {
            digest: format!("sha256:{hash}"),
            bytes,
            legacy_only: i < 2,
            source_version: ["964751881", "964737114", plan::REVISION][i].into(),
        }
    })
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Scope {
    account: String,
    workload: String,
    device: String,
    assignment_epoch: i64,
    deployment_generation: i64,
    intent: String,
    artifact_manifest: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    scope: Scope,
    challenge: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    task: i64,
    binding: Binding,
    resources: Vec<Resource>,
    receive_only: bool,
    generation: i64,
    sent_ms: i64,
    nonce: String,
}
fn hash(v: &Value) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, v.to_string().as_bytes()))
}
fn scope(row: &PgRow) -> Result<Scope, ApiError> {
    let account: &str = row.try_get("account")?;
    let device: &str = row.try_get("device")?;
    let task: i64 = row.try_get("task")?;
    let intent: &str = row.try_get("intent")?;
    Ok(Scope {
        account: hash(&json!(["account", account])),
        workload: hash(&json!(["workload", account, task])),
        device: hash(&json!(["device", account, device])),
        intent: hash(&json!(["intent", account, intent])),
        artifact_manifest: hash(&json!([
            "burncloud/d12/v1",
            plan::MODEL,
            plan::FILES,
            resources()
        ])),
        assignment_epoch: row.try_get("epoch")?,
        deployment_generation: row.try_get("deployment")?,
    })
}

const LOCK: &str = "SELECT o.*, floor(extract(epoch FROM o.expires_at)*1000)::bigint AS expires,
 t.snapshot,r.*, o.receive_approved AND o.receive_key=r.device_key
 AND o.assignment_epoch=r.epoch AND o.deployment_generation=r.deployment
 AND o.seed_roots=r.roots AND o.seed_nodes=r.nodes AS enrolled,
 a.enabled AND a.role='customer' AS active_account,
 r.revoked_at IS NOT NULL AS terminal,r.activated_at IS NOT NULL AS activated
 FROM console_receive_assignments r JOIN console_local_tasks t ON r.task=t.task
 JOIN console_local_offers o ON (o.account,o.intent)=(t.account,t.intent)
 JOIN console_accounts a ON a.account=t.account
 WHERE r.task=$1 FOR UPDATE OF r FOR SHARE OF a,t,o";

async fn now(c: &mut PgConnection) -> Result<i64, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(c)
            .await?,
    )
}
fn message(origin: &str, action: &str, body: &[u8]) -> Vec<u8> {
    [
        format!("burncloud/node/v1/resources/{action}\n{origin}\n").as_bytes(),
        body,
    ]
    .concat()
}

struct Lease {
    generation: i64,
    until: i64,
    ids: Vec<String>,
    seeds: Seeds,
    binding: String,
}
impl Lease {
    fn read(row: &PgRow) -> Result<Self, ApiError> {
        let seeds = Seeds {
            roots: row
                .try_get::<Vec<String>, _>("roots")?
                .try_into()
                .map_err(|_| unavailable())?,
            nodes: row
                .try_get::<Vec<String>, _>("nodes")?
                .try_into()
                .map_err(|_| unavailable())?,
        };
        let generation = row.try_get("generation")?;
        Ok(Self {
            seeds,
            generation,
            binding: row
                .try_get::<Option<String>, _>("binding")?
                .unwrap_or_default(),
            ids: row.try_get("ids")?,
            until: row.try_get("until_ms")?,
        })
    }
    fn load(row: &PgRow, q: &Request) -> Result<Self, ApiError> {
        let mut lease = Self::read(row)?;
        let binding = hash(&json!([
            q.binding,
            lease.seeds.roots,
            lease.seeds.nodes,
            row.try_get::<&[u8], _>("device_key")?
        ]));
        if q.binding.scope != scope(row)? || (lease.generation > 0 && lease.binding != binding) {
            return Err(denied());
        }
        lease.binding = binding;
        Ok(lease)
    }
    async fn expire(&self, c: &mut PgConnection, task: i64) -> Result<bool, ApiError> {
        if !self.seeds.revoke(&self.ids, true).await {
            return Ok(false);
        }
        sqlx::query("UPDATE console_receive_assignments SET ids='{}' WHERE task=$1")
            .bind(task)
            .execute(&mut *c)
            .await?;
        self.event(c, task, "expired").await?;
        Ok(true)
    }
    async fn event(&self, c: &mut PgConnection, task: i64, action: &str) -> Result<(), ApiError> {
        sqlx::query(
            "INSERT INTO console_receive_events(task,generation,action,until_ms)
             VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
        )
        .bind(task)
        .bind(self.generation)
        .bind(action)
        .bind(self.until)
        .execute(c)
        .await?;
        Ok(())
    }
}
fn status(q: &Request, state: &str) -> Value {
    json!({"binding":q.binding,"generation":q.generation,"status":state})
}

async fn issue(
    db: &PgPool,
    c: &mut PgConnection,
    q: &Request,
    lease: &mut Lease,
    limit: i64,
    cap: i64,
) -> ApiResult {
    let start = now(c).await?;
    let seconds = cap.min((limit - start) / 1000 - 12);
    if seconds < 60 || lease.generation >= 32 {
        return Err(conflict());
    }
    let (ids, links) = lease.seeds.issue(seconds, db, q.task).await?;
    journal::accept(c, q.task).await?;
    let previous = (lease.generation > 0).then_some(lease.generation);
    lease.generation += 1;
    lease.until = start + (seconds - 5) * 1000;
    lease.ids = ids;
    let mut fingerprints = Vec::new();
    let mut tables = Vec::new();
    for link in &links {
        let (capability, index) = source::identity(link)?;
        fingerprints.push(capability);
        tables.push(index);
    }
    let updated = sqlx::query(
        "UPDATE console_receive_assignments SET generation=$2,until_ms=$3,
 ids=$4,binding=$5,used=used || $6::text[],piece_tables=$7
 WHERE task=$1 AND NOT (used && $6::text[]) AND (generation=0 OR piece_tables=$7)
 AND cardinality(ARRAY(SELECT DISTINCT x FROM unnest($6::text[]) x))=3 AND revoked_at IS NULL
 AND $3>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    )
    .bind(q.task)
    .bind(lease.generation)
    .bind(lease.until)
    .bind(&lease.ids)
    .bind(&lease.binding)
    .bind(fingerprints)
    .bind(tables)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        sqlx::query("UPDATE console_receive_assignments SET ids=$2 WHERE task=$1")
            .bind(q.task)
            .bind(&lease.ids)
            .execute(&mut *c)
            .await?;
        lease.generation = q.generation;
        lease.until = 0;
        return stop(c, q, lease).await;
    }
    let action = if previous.is_some() {
        "renew"
    } else {
        "authorize"
    };
    lease.event(c, q.task, action).await?;
    Ok(
        json!({"previous_status":previous.map(|_|status(q,"naturally_expired")),
 "grant":{"binding":q.binding,"resources":q.resources,"receive_only":true,
 "generation":lease.generation,"previous":previous,"expires_at_ms":lease.until,"links":links},
 "status":{"binding":q.binding,"generation":lease.generation,"status":"active"}}),
    )
}

async fn change(
    db: &PgPool,
    c: &mut PgConnection,
    row: &PgRow,
    q: &Request,
    action: &str,
    l: &mut Lease,
) -> ApiResult {
    let at = now(c).await?;
    let limit: i64 = row.try_get("expires")?;
    let activated = row.try_get::<bool, _>("activated")?;
    let approved = row.try_get::<bool, _>("approved")?
        && row.try_get::<Option<bool>, _>("enrolled")? == Some(true)
        && row.try_get::<bool, _>("active_account")?
        && !row.try_get::<bool, _>("revoked")?
        && limit > at
        && !row.try_get::<bool, _>("terminal")?
        && snapshot(row)?.map(|s| s.0.to_string()).as_deref() == Some(row.try_get("snapshot")?);
    if q.generation > l.generation || q.generation < 0 {
        return Err(conflict());
    }
    if action == "revoke" || !approved {
        return stop(c, q, l).await;
    }
    if action == "authorize" && l.generation == 0 {
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM console_receive_assignments prior
             JOIN console_local_tasks t ON prior.task=t.task
             WHERE t.account=$1 AND (t.snapshot::jsonb->>'device')=$2
             AND ((prior.task<>$3 AND cardinality(prior.ids)>0)
               OR EXISTS(SELECT FROM console_receive_orphans j WHERE j.task=prior.task)))",
        )
        .bind(row.try_get::<&str, _>("account")?)
        .bind(row.try_get::<&str, _>("device")?)
        .bind(q.task)
        .fetch_one(&mut *c)
        .await?;
        if pending {
            return Err(conflict());
        }
        return issue(db, c, q, l, limit, row.try_get("receive_seconds")?).await;
    }
    if q.generation == 0 || (action != "status" && q.generation != l.generation) {
        return Err(conflict());
    }
    if q.generation < l.generation {
        return Ok(json!({"status":status(q,"naturally_expired")}));
    }
    let expired = at >= l.until || l.ids.is_empty();
    if !expired {
        if !matches!(action, "status" | "activate") || (action == "activate" && activated) {
            return Err(conflict());
        }
        if !matches!(l.seeds.live(&l.ids).await, Ok(true)) {
            return stop(c, q, l).await;
        }
    }
    if expired || now(c).await? >= l.until {
        if action != "status" && (action != "renew" || activated || l.generation >= 32) {
            return Err(conflict());
        }
        if !l.ids.is_empty() && !l.expire(c, q.task).await? {
            return stop(c, q, l).await;
        }
        if action == "status" {
            return Ok(json!({"status":status(q,"naturally_expired")}));
        }

        return issue(db, c, q, l, limit, row.try_get("receive_seconds")?).await;
    }
    if action == "activate" {
        let changed = sqlx::query(
            "UPDATE console_receive_assignments SET activated_at=clock_timestamp()
 WHERE task=$1 AND generation=$2 AND revoked_at IS NULL AND activated_at IS NULL
 AND until_ms>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
        )
        .bind(q.task)
        .bind(q.generation)
        .execute(&mut *c)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(conflict());
        }
        l.event(c, q.task, "activate").await?;
    }
    Ok(json!({"status":status(q,"active"),"expires_at_ms":l.until,"publish":action=="activate"}))
}

async fn stop(c: &mut PgConnection, q: &Request, l: &Lease) -> ApiResult {
    retirement::revoke(c, q.task, l).await?;
    Ok(json!({"status":status(q,"revoked")}))
}

pub(crate) async fn dispatch(
    db: &PgPool,
    origin: &str,
    action: &str,
    signature: &str,
    body: &[u8],
) -> ApiResult {
    if !matches!(
        action,
        "authorize" | "status" | "renew" | "revoke" | "activate"
    ) {
        return Err(ApiError::new(404, "not_found"));
    }
    let q: Request = parse(body)?;
    if !q.receive_only
        || q.resources != resources()
        || !valid_hex(&q.binding.challenge, 64)
        || !valid_hex(&q.nonce, 64)
        || q.binding.challenge == "0".repeat(64)
        || q.task <= 0
    {
        return Err(invalid());
    }
    let sig = URL_SAFE_NO_PAD.decode(signature).map_err(|_| denied())?;
    let key: Vec<u8> =
        sqlx::query_scalar("SELECT device_key FROM console_receive_assignments WHERE task=$1")
            .bind(q.task)
            .fetch_optional(db)
            .await?
            .ok_or_else(denied)?;
    UnparsedPublicKey::new(&ED25519, &key)
        .verify(&message(origin, action, body), &sig)
        .map_err(|_| denied())?;
    let fresh = sqlx::query(
        "INSERT INTO console_receive_nonces VALUES($1,decode($2,'hex')) ON CONFLICT DO NOTHING",
    )
    .bind(q.task)
    .bind(&q.nonce)
    .execute(db)
    .await?
    .rows_affected()
        == 1;
    let mut tx = db.begin().await?;
    sqlx::query("SET LOCAL lock_timeout='2s'")
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query(LOCK)
        .bind(q.task)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(denied)?;
    if row.try_get::<&[u8], _>("device_key")? != key
        || (!fresh && (action != "revoke" || !row.try_get::<bool, _>("terminal")?))
        || now(&mut tx).await?.abs_diff(q.sent_ms) > 15_000
    {
        return Err(denied());
    }
    let mut l = Lease::load(&row, &q)?;
    let prior_ids = l.ids.clone();
    let result = async {
        let mut response = change(db, &mut tx, &row, &q, action, &mut l).await?;
        response["nonce"] = json!(q.nonce);
        response["server_time_ms"] = json!(now(&mut tx).await?);
        tx.commit().await?;
        Ok::<_, ApiError>(response)
    }
    .await;
    if result.is_err() && prior_ids != l.ids {
        l.seeds.revoke(&l.ids, false).await;
    }
    let response = result?;
    if response["status"]["status"] == "revoked" {
        retirement::recover(db, q.task).await?;
        if !matches!(action, "status" | "revoke") {
            return Err(denied());
        }
    }
    Ok(response)
}
