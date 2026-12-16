//! Console identities do not accept API credentials. Only the relay may open a USD account.
//! The same INSERT enforces both username and operation uniqueness. A racing
//! loser must prove its credentials against the winner's committed row.

use std::num::NonZeroU32;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest::{digest, Context, SHA256},
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use sqlx::{PgConnection, PgPool};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

use crate::{Actor, ApiError, State};

mod schema;
#[cfg(test)]
mod tests;

pub use schema::migrate;

static HASH_WORKERS: Semaphore = Semaphore::const_new(4);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    username: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    username: String,
    password: String,
    operation: String,
}

fn bad_input() -> ApiError {
    ApiError::new(400, "invalid_input")
}

fn bad_login() -> ApiError {
    ApiError::new(401, "invalid_credentials")
}

fn expired() -> ApiError {
    ApiError::new(401, "unauthorized")
}

fn unavailable() -> ApiError {
    ApiError::new(503, "authentication_unavailable")
}

fn limited() -> ApiError {
    ApiError::new(429, "rate_limited")
}

pub(crate) fn valid_password(password: &str) -> bool {
    (10..=256).contains(&password.len()) && !password.contains('\0')
}

fn parse(body: &[u8]) -> Result<Credentials, ApiError> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(bad_input());
    }
    normalize(serde_json::from_slice(body).map_err(|_| bad_input())?)
}

fn normalize(mut fields: Credentials) -> Result<Credentials, ApiError> {
    let name = fields.username.as_bytes();
    if !(3..=96).contains(&name.len())
        || !name[0].is_ascii_alphanumeric()
        || !name
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(b))
        || !valid_password(&fields.password)
    {
        return Err(bad_input());
    }
    fields.username.make_ascii_lowercase();
    Ok(fields)
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut bytes = [0_u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| unavailable())?;
    Ok(bytes)
}

/// # Errors
/// Returns an error when no worker is available or derivation fails.
pub async fn derive(password: String, salt: [u8; 32]) -> Result<[u8; 32], ApiError> {
    let permit = HASH_WORKERS.try_acquire().map_err(|_| limited())?;
    let rounds = NonZeroU32::new(600_000).ok_or_else(unavailable)?;
    tokio::task::spawn_blocking(move || {
        let mut key = [0_u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            rounds,
            &salt,
            password.as_bytes(),
            &mut key,
        );
        drop(permit);
        key
    })
    .await
    .map_err(|_| unavailable())
}

fn realm(ops: bool) -> &'static str {
    if ops {
        "admin"
    } else {
        "customer"
    }
}

async fn reserve(pool: &PgPool, ops: bool, username: &str) -> Result<i64, ApiError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(21163457, $1)")
        .bind(i32::from(ops))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM console_attempts WHERE role=$1 AND at <= now() - INTERVAL '5 minutes'",
    )
    .bind(realm(ops))
    .execute(&mut *tx)
    .await?;
    let attempt = sqlx::query_scalar(
        "INSERT INTO console_attempts(role, username)
         SELECT $1, $2 FROM console_attempts WHERE role=$1
         HAVING count(*) FILTER (WHERE at > now() - INTERVAL '1 minute') < 60
         AND count(*) FILTER (WHERE username=$2 AND failed) < 5 RETURNING id",
    )
    .bind(realm(ops))
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(limited)?;
    tx.commit().await?;
    Ok(attempt)
}

struct Proof {
    account: String,
    salt: [u8; 32],
    hash: [u8; 32],
}

impl Proof {
    async fn register(password: String) -> Result<Self, ApiError> {
        let account = format!("u_{:032x}", u128::from_be_bytes(random()?));
        let salt = random()?;
        let hash = derive(password, salt).await?;
        Ok(Self {
            account,
            salt,
            hash,
        })
    }

    async fn authenticate(
        pool: &PgPool,
        role: &str,
        username: &str,
        password: String,
    ) -> Result<Self, ApiError> {
        let record: Option<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
            "SELECT account, salt, password_digest FROM console_accounts
             WHERE username=$1 AND role=$2 AND enabled",
        )
        .bind(username)
        .bind(role)
        .fetch_optional(pool)
        .await?;
        let (account, salt, expected) = match record {
            Some((account, salt, hash)) => {
                (account, salt.try_into().map_err(|_| unavailable())?, hash)
            }
            None => (String::new(), random()?, vec![0; 32]),
        };
        let hash = derive(password, salt).await?;
        if !bool::from(hash.ct_eq(&expected)) || account.is_empty() {
            return Err(bad_login());
        }
        Ok(Self {
            account,
            salt,
            hash,
        })
    }

    async fn enroll(
        db: &PgPool,
        username: &str,
        password: String,
        operation: Option<&[u8]>,
    ) -> Result<Self, ApiError> {
        let replay = operation.map(|op| (op, password.clone()));
        let proof = Self::register(password).await?;
        let inserted = sqlx::query_scalar::<_, String>(
            "INSERT INTO console_accounts(account,username,role,salt,password_digest,registration_digest)
             VALUES ($1,$2,'customer',$3,$4,$5) ON CONFLICT DO NOTHING
             RETURNING account",
        )
        .bind(&proof.account)
        .bind(username)
        .bind(proof.salt.as_slice())
        .bind(proof.hash.as_slice())
        .bind(operation)
        .fetch_optional(db)
        .await?;
        if inserted.is_some() {
            return Ok(proof);
        }
        let (operation, password) = replay.ok_or_else(|| ApiError::new(409, "username_taken"))?;
        let conflict = || ApiError::new(409, "registration_conflict");
        let original: String = sqlx::query_scalar(
            "SELECT account FROM console_accounts WHERE username=$1 AND registration_digest=$2",
        )
        .bind(username)
        .bind(operation)
        .fetch_optional(db)
        .await?
        .ok_or_else(conflict)?;
        let proof = Self::authenticate(db, "customer", username, password).await?;
        if proof.account != original {
            return Err(conflict());
        }
        Ok(proof)
    }

    async fn ensure_balance(&self, state: &State) -> Result<(), ApiError> {
        let open = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM balances WHERE account=$1 AND currency='usd')",
        )
        .bind(&self.account)
        .fetch_one(&state.db)
        .await?;
        if !open {
            let result = state
                .admin(
                    "accounts",
                    serde_json::json!({"account":self.account,"currency":"USD"}),
                )
                .await?;
            if !matches!(result["outcome"].as_str(), Some("created" | "already_open")) {
                return Err(unavailable());
            }
        }
        Ok(())
    }

    async fn confirm(
        &self,
        db: &mut PgConnection,
        username: &str,
        role: &str,
    ) -> Result<(), ApiError> {
        sqlx::query_scalar::<_, String>(
            "SELECT account FROM console_accounts WHERE account=$1 AND username=$2
             AND role=$3 AND enabled AND salt=$4 AND password_digest=$5 FOR UPDATE",
        )
        .bind(&self.account)
        .bind(username)
        .bind(role)
        .bind(self.salt.as_slice())
        .bind(self.hash.as_slice())
        .fetch_optional(db)
        .await?
        .ok_or_else(bad_login)?;
        Ok(())
    }
}

fn csrf_for(token: &str) -> String {
    let mut digest = Context::new(&SHA256);
    digest.update(b"burncloud-console:csrf:v1:");
    digest.update(token.as_bytes());
    URL_SAFE_NO_PAD.encode(digest.finish())
}

/// # Errors
/// Rejects invalid credentials, disallowed registration and unavailable account storage.
pub async fn login(
    state: &State,
    body: &[u8],
    register: bool,
) -> Result<(Actor, String, String), ApiError> {
    if state.ops && register {
        return Err(ApiError::new(403, "forbidden"));
    }
    sign_in(state, parse(body)?, register, None).await
}

/// # Errors
/// Rejects invalid registration data, conflicting attempts and incomplete account creation.
pub async fn register_once(
    state: &State,
    body: &[u8],
) -> Result<(Actor, String, String), ApiError> {
    if state.ops || !state.identity_v2 {
        return Err(ApiError::new(403, "forbidden"));
    }
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(bad_input());
    }
    let Registration {
        username,
        password,
        operation,
    } = serde_json::from_slice(body).map_err(|_| bad_input())?;
    let operation = crate::identity_v2::operation(&operation)?;
    let fields = normalize(Credentials { username, password })?;
    sign_in(state, fields, true, Some(operation.as_ref())).await
}

async fn sign_in(
    state: &State,
    fields: Credentials,
    register: bool,
    operation: Option<&[u8]>,
) -> Result<(Actor, String, String), ApiError> {
    let Credentials { username, password } = fields;
    if register && (username == "admin" || username.starts_with("ops.")) {
        return Err(ApiError::new(409, "username_taken"));
    }
    let attempt = reserve(&state.db, state.ops, &username).await?;
    let role = realm(state.ops);
    let proof = if register {
        Proof::enroll(&state.db, &username, password, operation).await?
    } else {
        Proof::authenticate(&state.db, role, &username, password).await?
    };
    sqlx::query("UPDATE console_attempts SET failed=false WHERE id=$1")
        .bind(attempt)
        .execute(&state.db)
        .await?;
    if !state.ops {
        proof.ensure_balance(state).await.map_err(|error| {
            if register {
                ApiError::new(503, "account_pending")
            } else {
                error
            }
        })?;
    }
    let token = URL_SAFE_NO_PAD.encode(random::<32>()?);
    let mut tx = state.db.begin().await?;
    proof.confirm(&mut tx, &username, role).await?;
    if operation.is_some() {
        sqlx::query("SELECT 1 FROM balances WHERE account=$1 AND currency='usd' FOR KEY SHARE")
            .bind(&proof.account)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ApiError::new(503, "account_pending"))?;
    }
    sqlx::query(
        "DELETE FROM console_sessions
         WHERE last_seen<=console_now_ms()-1800000 OR issued_at<=console_now_ms()-43200000",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO console_sessions(token_hash,account) VALUES ($1,$2)")
        .bind(digest(&SHA256, token.as_bytes()).as_ref())
        .bind(&proof.account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let actor = Actor {
        account: proof.account,
        username,
        role: role.to_owned(),
    };
    let csrf = csrf_for(&token);
    Ok((actor, token, csrf))
}

/// # Errors
/// Rejects expired sessions, failed request checks and exhausted request limits.
pub async fn verify(
    state: &State,
    token: &str,
    csrf: Option<&str>,
    interactive: bool,
) -> Result<(Actor, String), ApiError> {
    if token.len() != 43 {
        return Err(expired());
    }
    let expected = csrf_for(token);
    if csrf.is_some_and(|value| !bool::from(expected.as_bytes().ct_eq(value.as_bytes()))) {
        return Err(ApiError::new(403, "invalid_csrf"));
    }
    let role = realm(state.ops);
    let (account, username, admitted):(String,String,bool) = sqlx::query_as(
        "UPDATE console_sessions s SET
         last_seen=CASE WHEN $3 AND (s.window_start<=console_now_ms()-60000 OR s.window_requests<240)
            THEN GREATEST(s.last_seen,console_now_ms()) ELSE s.last_seen END,
         window_start=CASE WHEN s.window_start<=console_now_ms()-60000
            THEN console_now_ms() ELSE s.window_start END,
         window_requests=CASE WHEN s.window_start<=console_now_ms()-60000
            THEN 1 ELSE LEAST(s.window_requests+1,241) END
         FROM console_accounts a WHERE s.account=a.account AND s.token_hash=$1
         AND a.enabled AND a.role=$2 AND s.last_seen>console_now_ms()-1800000
         AND s.issued_at>console_now_ms()-43200000 RETURNING a.account, a.username, s.window_requests<=240",
    )
    .bind(digest(&SHA256, token.as_bytes()).as_ref())
    .bind(role)
    .bind(interactive)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(expired)?;
    if !admitted {
        return Err(limited());
    }
    Ok((
        Actor {
            account,
            username,
            role: role.to_owned(),
        },
        expected,
    ))
}

/// # Errors
/// Reports failures while invalidating the session in the database.
pub async fn logout(state: &State, token: &str) -> Result<(), ApiError> {
    sqlx::query(
        "DELETE FROM console_sessions s USING console_accounts a
         WHERE s.account=a.account AND s.token_hash=$1 AND a.role=$2",
    )
    .bind(digest(&SHA256, token.as_bytes()).as_ref())
    .bind(realm(state.ops))
    .execute(&state.db)
    .await?;
    Ok(())
}

/// # Errors
/// Returns an error if the configured owner cannot be authenticated.
pub async fn verify_owner(db: &PgPool, password: String) -> Result<(), ApiError> {
    let owner = Proof::authenticate(db, "admin", "admin", password).await?;
    if owner.account != "ops_admin" {
        return Err(bad_login());
    }
    Ok(())
}
