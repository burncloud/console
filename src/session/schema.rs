//! Atomic account, authentication window and session bootstrap for a local console pair.

use super::{bad_input, derive, random, valid_password, ApiError, State};

const SCHEMA: &str = "
CREATE OR REPLACE FUNCTION console_now_ms() RETURNS BIGINT
LANGUAGE sql STABLE AS $$
    SELECT floor(extract(epoch FROM statement_timestamp())*1000)::BIGINT
$$;
CREATE TABLE IF NOT EXISTS console_accounts (
    account TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE CHECK (username=lower(username)),
    role TEXT NOT NULL CHECK (role IN ('customer','admin')),
    enabled BOOLEAN NOT NULL DEFAULT true,
    created_at BIGINT NOT NULL DEFAULT console_now_ms(),
    salt BYTEA NOT NULL CHECK (octet_length(salt)=32),
    password_digest BYTEA NOT NULL CHECK (octet_length(password_digest)=32)
);
ALTER TABLE console_accounts
    ADD COLUMN IF NOT EXISTS registration_digest BYTEA
        CONSTRAINT console_registration_digest CHECK (registration_digest IS NULL
            OR (octet_length(registration_digest)=32 AND role='customer')),
    ADD COLUMN IF NOT EXISTS operator_profile TEXT,
    ADD COLUMN IF NOT EXISTS profile_revision BIGINT NOT NULL DEFAULT 1 CHECK (profile_revision>0),
    ADD COLUMN IF NOT EXISTS provisioned BOOLEAN NOT NULL DEFAULT false;
CREATE UNIQUE INDEX IF NOT EXISTS console_registration_once
    ON console_accounts(registration_digest) WHERE registration_digest IS NOT NULL;
UPDATE console_accounts SET operator_profile='owner',provisioned=true
    WHERE role='admin' AND account='ops_admin' AND username='admin' AND operator_profile IS NULL;
ALTER TABLE console_accounts
    DROP CONSTRAINT IF EXISTS console_accounts_check,
    DROP CONSTRAINT IF EXISTS console_operator_identity,
    ADD CONSTRAINT console_operator_identity CHECK (
        (role='customer' AND username<>'admin' AND account NOT LIKE 'ops!_%' ESCAPE '!'
            AND operator_profile IS NULL AND NOT provisioned)
        OR (role='admin' AND operator_profile IS NOT NULL AND (
            (username='admin' AND account='ops_admin' AND operator_profile='owner' AND provisioned)
            OR (username COLLATE \"C\" ~ '^ops[.][a-z0-9][a-z0-9._-]{0,31}$'
                AND account COLLATE \"C\" ~ '^ops_[0-9a-f]{32}$'
                AND operator_profile IN ('auditor','support','catalog','finance','disabled')
                AND enabled=(operator_profile<>'disabled') AND (provisioned OR NOT enabled))
        ))
    );
CREATE TABLE IF NOT EXISTS console_sessions (
    token_hash BYTEA PRIMARY KEY CHECK (octet_length(token_hash)=32),
    account TEXT NOT NULL REFERENCES console_accounts(account) ON DELETE CASCADE,
    issued_at BIGINT NOT NULL DEFAULT console_now_ms(),
    last_seen BIGINT NOT NULL DEFAULT console_now_ms()
);
ALTER TABLE console_sessions ADD COLUMN IF NOT EXISTS window_start BIGINT NOT NULL DEFAULT console_now_ms();
ALTER TABLE console_sessions ADD COLUMN IF NOT EXISTS window_requests INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS console_sessions_user ON console_sessions(account);
CREATE INDEX IF NOT EXISTS console_sessions_idle ON console_sessions(last_seen);
CREATE INDEX IF NOT EXISTS console_sessions_absolute ON console_sessions(issued_at);
CREATE OR REPLACE FUNCTION console_invalidate() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
BEGIN
    DELETE FROM console_sessions WHERE account=OLD.account;
    RETURN NEW;
END
$$;
CREATE OR REPLACE TRIGGER console_invalidate_sessions
AFTER UPDATE OF enabled, role, username, password_digest, salt, operator_profile, profile_revision ON console_accounts
FOR EACH ROW WHEN (
    NEW.enabled IS DISTINCT FROM OLD.enabled OR NEW.role IS DISTINCT FROM OLD.role OR
    NEW.username IS DISTINCT FROM OLD.username OR NEW.salt IS DISTINCT FROM OLD.salt OR
    NEW.password_digest IS DISTINCT FROM OLD.password_digest OR
    NEW.operator_profile IS DISTINCT FROM OLD.operator_profile OR
    NEW.profile_revision IS DISTINCT FROM OLD.profile_revision
)
EXECUTE FUNCTION console_invalidate();
CREATE TABLE IF NOT EXISTS console_attempts (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    role TEXT NOT NULL,
    username TEXT NOT NULL,
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    failed BOOLEAN NOT NULL DEFAULT true
);
";

pub(crate) async fn migrate(state: &State, ops_password: &str) -> Result<(), ApiError> {
    if !valid_password(ops_password) {
        return Err(bad_input());
    }
    let salt = random()?;
    let hash = derive(ops_password.to_owned(), salt).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(21163457, 2)")
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
    sqlx::raw_sql(crate::ops::admission::SCHEMA)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(crate::inference::SCHEMA)
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(crate::customer::deploy::SCHEMA)
        .execute(&mut *tx)
        .await?;
    #[cfg(target_os = "linux")]
    sqlx::raw_sql(crate::customer::deploy::authority::SCHEMA)
        .execute(&mut *tx)
        .await?;
    #[cfg(target_os = "linux")]
    sqlx::raw_sql(crate::customer::deploy::authority::retirement::SCHEMA)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO console_accounts(account,username,role,salt,password_digest,operator_profile,provisioned)
         VALUES ('ops_admin','admin','admin',$1,$2,'owner',true) ON CONFLICT (username) DO NOTHING",
    )
    .bind(salt.as_slice())
    .bind(hash.as_slice())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
