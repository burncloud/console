//! Opt-in customer operations. The key and its receipt share one identity DB
//! commit. Hold business DB authority locks through that commit, never transfer
//! a credential to a second service or persist the plaintext for later replay.
//! A receipt read must first take the writer's advisory lock, then recheck the
//! session and query in a fresh READ COMMITTED snapshot. A lock hash collision
//! only serializes unrelated operations. Keys follow identity-postgres/material.rs.
use crate::{session, Actor, ApiError, ApiResult, State};
use ring::digest::{digest, Digest, SHA256};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};

/// # Errors
/// Returns an error if the database cannot apply the required schema changes.
pub async fn migrate(identity: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = identity.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(21163457, 3)")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS console_key_receipts (
            account TEXT COLLATE \"C\" NOT NULL,
            operation_digest BYTEA NOT NULL CHECK (octet_length(operation_digest)=32),
            key_id TEXT NOT NULL UNIQUE REFERENCES api_keys(key_id),
            PRIMARY KEY (account, operation_digest)
        )",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    operation: String,
}

pub(crate) fn operation(value: &str) -> Result<Digest, ApiError> {
    if !(1..=96).contains(&value.len())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
    {
        return Err(ApiError::new(422, "invalid_operation"));
    }
    Ok(digest(&SHA256, value.as_bytes()))
}

fn parse(body: &[u8]) -> Result<Digest, ApiError> {
    let invalid = || ApiError::new(400, "invalid_request");
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let request: Request = serde_json::from_slice(body).map_err(|_| invalid())?;
    operation(&request.operation)
}

async fn guard(db: &mut PgConnection, account: &str, token: &str) -> Result<(), ApiError> {
    sqlx::query(
        "SELECT 1 FROM console_accounts a
         JOIN console_sessions s USING(account) JOIN balances b USING(account)
         WHERE a.role='customer' AND a.enabled AND a.account=$1 AND b.currency='usd'
         AND s.token_hash=$2 AND s.last_seen>console_now_ms()-1800000
         AND s.issued_at>console_now_ms()-43200000
         AND NOT EXISTS(SELECT 1 FROM router_disabled_accounts d WHERE d.account=a.account)
         FOR SHARE OF a, s FOR KEY SHARE OF b",
    )
    .bind(account)
    .bind(digest(&SHA256, token.as_bytes()).as_ref())
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::new(403, "forbidden"))?;
    Ok(())
}

/// # Errors
/// Rejects invalid key operations, stale sessions and failed database transactions.
pub async fn keys(
    state: &State,
    actor: &Actor,
    token: &str,
    body: &[u8],
    receipt: bool,
) -> ApiResult {
    if state.ops || !state.identity_v2 || actor.role != "customer" {
        return Err(ApiError::new(403, "forbidden"));
    }
    let op = parse(body)?;
    let account = &actor.account;
    let mut tx = state.identity.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout='3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1), hashtext(encode($2,'hex')))")
        .bind(account)
        .bind(op.as_ref())
        .execute(&mut *tx)
        .await?;
    let mut auth = state.db.begin().await?;
    guard(&mut auth, account, token).await?;
    let prior: Option<String> = sqlx::query_scalar(
        "SELECT key_id FROM console_key_receipts WHERE account=$1 AND operation_digest=$2",
    )
    .bind(account)
    .bind(op.as_ref())
    .fetch_optional(&mut *tx)
    .await?;
    let result = if receipt {
        json!({"key_id": prior})
    } else if prior.is_some() {
        return Err(ApiError::new(409, "operation_conflict"));
    } else {
        issue(&mut tx, account, op.as_ref()).await?
    };
    tx.commit().await?;
    auth.commit().await?;
    Ok(result)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 15)]));
    }
    output
}

async fn issue(tx: &mut PgConnection, account: &str, op: &[u8]) -> ApiResult {
    let id = hex(&session::random::<16>()?);
    let prefix = &id[..8];
    let plaintext = format!("{id}.{}", hex(&session::random::<32>()?));
    let hash = hex(digest(&SHA256, plaintext.as_bytes()).as_ref());
    sqlx::query(
        "INSERT INTO api_keys (key_id, account, hash, prefix, status, created_at)
         VALUES ($1,$2,$3,$4,'active',floor(extract(epoch FROM clock_timestamp())*1000)::bigint) RETURNING key_id",
    )
    .bind(&id)
    .bind(account)
    .bind(hash)
    .bind(prefix)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO console_key_receipts(account,operation_digest,key_id) VALUES ($1,$2,$3) RETURNING key_id",
    )
    .bind(account)
    .bind(op)
    .bind(&id)
    .fetch_one(tx)
    .await?;
    Ok(json!({"key_id":id,"prefix":prefix,"plaintext":plaintext}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_byte_exact_and_request_fields_are_unambiguous() {
        assert!(operation("aA0._:/-").is_ok());
        assert!(operation(&"x".repeat(96)).is_ok());
        for op in ["", "x ", " a", "x\n", "é", "x?", &"x".repeat(97)] {
            assert!(operation(op).is_err());
        }
        assert_ne!(
            operation("ABC").unwrap().as_ref(),
            operation("abc").unwrap().as_ref()
        );
        for input in [
            "{}",
            r#"["op"]"#,
            r#"{"operation":null}"#,
            r#"{"operation":"a","account":"other"}"#,
            r#"{"operation":"a","oper\u0061tion":"b"}"#,
        ] {
            assert!(parse(input.as_bytes()).is_err());
        }
    }
}
