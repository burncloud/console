//! A device attests to its own verification. Only a live, matching assignment can publish.
use super::{
    conflict, denied, hash, invalid, plan, status, valid_hex, ApiError, ApiResult, Lease,
    PgConnection, PgRow, Request, Row,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum LocalConsent {
    ReceiveOnly,
    PublishVerified,
}

pub(super) async fn check(
    c: &mut PgConnection,
    row: &PgRow,
    origin: &str,
    action: &str,
    q: &Request,
) -> Result<(), ApiError> {
    let required = match action {
        "authorize" | "renew" => Some(LocalConsent::ReceiveOnly),
        "activate" => Some(LocalConsent::PublishVerified),
        _ => None,
    };
    if required != q.local_consent {
        return Err(denied());
    }
    if action != "activate" && (q.activation_id.is_some() || q.verified_receipt_digest.is_some()) {
        return Err(invalid());
    }
    if action == "revoke" {
        return Ok(());
    }
    if !origin.starts_with("https://") || !row.try_get::<bool, _>("registered")? {
        return Err(denied());
    }
    sqlx::query(
        "SELECT 1 FROM console_receive_devices
         WHERE account=$1 AND device=$2 AND device_key=$3 AND issuer_origin=$4 AND epoch=$5 FOR SHARE",
    )
    .bind(row.try_get::<&str, _>("account")?)
    .bind(row.try_get::<&str, _>("device")?)
    .bind(row.try_get::<&[u8], _>("device_key")?)
    .bind(origin)
    .bind(q.binding.scope.assignment_epoch)
    .fetch_optional(c)
    .await?
    .ok_or_else(denied)?;
    Ok(())
}

pub(super) async fn decide(
    c: &mut PgConnection,
    row: &PgRow,
    q: &Request,
    lease: &Lease,
) -> ApiResult {
    let id = q
        .activation_id
        .as_deref()
        .filter(|s| valid_hex(s, 64) && s.bytes().any(|b| b != b'0'))
        .ok_or_else(invalid)?;
    let tables = row
        .try_get::<Option<Vec<String>>, _>("piece_tables")?
        .filter(|v| v.len() == 3)
        .ok_or_else(denied)?;
    let receipt = hash(&json!([
        "burncloud/d12/verified/v1",
        q.task,
        q.binding,
        q.generation,
        id,
        plan::FILES,
        q.resources,
        tables,
        [true, true, true]
    ]));
    if q.verified_receipt_digest.as_ref() != Some(&receipt) {
        return Err(denied());
    }
    if !row.try_get::<bool, _>("activated")? {
        let updated = sqlx::query(
            "UPDATE console_receive_assignments
             SET activated_at=clock_timestamp(), activation_id=$3,verified_receipt_digest=$4
             WHERE task=$1 AND generation=$2 AND revoked_at IS NULL AND activated_at IS NULL
             AND until_ms>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
        )
        .bind(q.task)
        .bind(q.generation)
        .bind(id)
        .bind(&receipt)
        .execute(&mut *c)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(conflict());
        }
        lease.event(c, q.task, "activate").await?;
    }
    let decided: i64 = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM activated_at)*1000)::bigint
         FROM console_receive_assignments WHERE task=$1 AND generation=$2
         AND activation_id=$3 AND verified_receipt_digest=$4 AND activated_at IS NOT NULL
         AND revoked_at IS NULL
         AND until_ms>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    )
    .bind(q.task)
    .bind(q.generation)
    .bind(id)
    .bind(&receipt)
    .fetch_optional(c)
    .await?
    .ok_or_else(conflict)?;
    Ok(
        json!({"status":status(q,"active"),"expires_at_ms":lease.until,"publish":true,
       "activation_id":id,"verified_receipt_digest":receipt,"activated_at_ms":decided}),
    )
}
