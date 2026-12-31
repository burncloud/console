//! Persist the Token admission decision independently of processes and network listeners.
//! An admitted request may finish after a pause. Never stop settlement or account reads.
use super::{fields, invalid, query, Actor, ApiError, ApiResult, State};
use serde_json::{json, Value};
use sqlx::PgPool;

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS console_token_gate(
        singleton boolean PRIMARY KEY CHECK(singleton), paused boolean NOT NULL,
        revision bigint NOT NULL CHECK(revision>=0));
    INSERT INTO console_token_gate VALUES(true,false,0) ON CONFLICT DO NOTHING;
    CREATE TABLE IF NOT EXISTS console_ops_alerts(
        id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
        source text NOT NULL CHECK (source IN ('token_pause','dependencies')),
        opened_at bigint NOT NULL, closed_at bigint, acknowledged_at bigint,
        acknowledged_by text, opened_by text, closed_by text,
        pause_revision bigint UNIQUE, resume_revision bigint UNIQUE,
        CHECK((acknowledged_by IS NULL)=(acknowledged_at IS NULL)),
        CHECK(acknowledged_at>=opened_at AND closed_at>=opened_at));
    CREATE UNIQUE INDEX IF NOT EXISTS console_open_alert ON console_ops_alerts(source)
        WHERE closed_at IS NULL;";

const LIST: &str = "SELECT row_to_json(t)::text FROM (
    SELECT id::text,source,opened_at,closed_at,opened_by,closed_by,
           pause_revision,resume_revision,acknowledged_by,acknowledged_at,
           coalesce(acknowledged_at,console_now_ms())-opened_at>300000 AS late
    FROM console_ops_alerts ORDER BY (acknowledged_at IS NULL) DESC,id DESC LIMIT 51 OFFSET $1
) t";

pub(crate) async fn admit(db: &PgPool) -> Result<(), ApiError> {
    let paused: bool = sqlx::query_scalar("SELECT paused FROM console_token_gate WHERE singleton")
        .fetch_one(db)
        .await?;
    if paused {
        return Err(ApiError::new(503, "token_admission_paused"));
    }
    Ok(())
}

async fn change(state: &State, actor: &Actor, data: &Value) -> ApiResult {
    fields(data, &["revision", "paused"])?;
    let revision = data["revision"].as_i64().ok_or_else(invalid)?;
    let paused = data["paused"].as_bool().ok_or_else(invalid)?;
    let mut tx = state.db.begin().await?;
    let next: i64 = sqlx::query_scalar(
        "UPDATE console_token_gate SET paused=$1,revision=revision+1
        WHERE singleton AND revision=$2 AND paused<>$1 RETURNING revision",
    )
    .bind(paused)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::new(409, "gate_conflict"))?;
    if paused {
        sqlx::query(
            "INSERT INTO console_ops_alerts(source,opened_at,opened_by,pause_revision)
                    VALUES('token_pause',console_now_ms(),$1,$2)",
        )
        .bind(&actor.account)
        .bind(next)
        .execute(&mut *tx)
        .await?;
    } else {
        let closed=sqlx::query("UPDATE console_ops_alerts SET closed_at=console_now_ms(),closed_by=$1,resume_revision=$2
            WHERE source='token_pause' AND closed_at IS NULL AND acknowledged_at IS NOT NULL AND pause_revision=$3")
            .bind(&actor.account).bind(next).bind(revision).execute(&mut *tx).await?;
        if closed.rows_affected() != 1 {
            return Err(ApiError::new(409, "acknowledgement_required"));
        }
    }
    tx.commit().await?;
    Ok(json!({"paused":paused,"revision":next}))
}

async fn acknowledge(state: &State, actor: &Actor, data: &Value) -> ApiResult {
    let id = super::approval::id(data)?;
    let (at, late): (i64, bool) = sqlx::query_as(
        "UPDATE console_ops_alerts SET
        acknowledged_by=$2, acknowledged_at=coalesce(acknowledged_at,console_now_ms())
        WHERE id=$1 AND (acknowledged_by IS NULL OR acknowledged_by=$2)
        RETURNING acknowledged_at,acknowledged_at-opened_at>300000",
    )
    .bind(id)
    .bind(&actor.account)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::new(409, "alert_conflict"))?;
    Ok(
        json!({"id":id.to_string(),"acknowledged_by":actor.account,"acknowledged_at":at,"late":late}),
    )
}

pub(super) async fn dispatch(
    state: &State,
    actor: &Actor,
    method: &str,
    path: &str,
    params: &str,
    body: &[u8],
) -> ApiResult {
    match (method, path) {
        ("GET", "/alerts") if body.is_empty() => {
            query::rows(&state.db, LIST, "alerts", params).await
        }
        ("GET", "/token-gate") if body.is_empty() && params.is_empty() => {
            let (paused, revision): (bool, i64) =
                sqlx::query_as("SELECT paused,revision FROM console_token_gate WHERE singleton")
                    .fetch_one(&state.db)
                    .await?;
            Ok(json!({"paused":paused,"revision":revision}))
        }
        ("POST", _) if params.is_empty() => {
            let data: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
            match path {
                "/alerts/ack" => acknowledge(state, actor, &data).await,
                "/token-gate" => change(state, actor, &data).await,
                _ => Err(invalid()),
            }
        }
        _ => Err(invalid()),
    }
}
