//! Independent commits survive rollback of the delivery transaction, which locks the assignment.
use super::{conflict, ApiError, Lease, PgConnection, PgPool, Row};

pub(super) async fn accept(c: &mut PgConnection, task: i64) -> Result<(), ApiError> {
    let rows = sqlx::query("DELETE FROM console_receive_orphans WHERE task=$1")
        .bind(task)
        .execute(c)
        .await?;
    if rows.rows_affected() != 2 {
        return Err(conflict());
    }
    Ok(())
}

pub(super) async fn drain(
    c: &mut PgConnection,
    task: i64,
    lease: &Lease,
) -> Result<bool, ApiError> {
    let pending = sqlx::query("SELECT model,ids FROM console_receive_orphans WHERE task=$1")
        .bind(task)
        .fetch_all(&mut *c)
        .await?;
    let mut clean = true;
    for row in pending {
        let model: bool = row.try_get("model")?;
        let ids: Vec<String> = row.try_get("ids")?;
        let mut done = true;
        for id in ids {
            done &= !lease.ids.contains(&id)
                && lease.seeds.withdraw(usize::from(model), &id, false).await;
        }
        let sql = if done {
            "DELETE FROM console_receive_orphans WHERE task=$1 AND model=$2"
        } else {
            clean = false;
            "UPDATE console_receive_orphans SET retry_at=clock_timestamp()+interval '1 second'
             WHERE task=$1 AND model=$2"
        };
        sqlx::query(sql)
            .bind(task)
            .bind(model)
            .execute(&mut *c)
            .await?;
    }
    Ok(clean)
}

pub(super) async fn step(db: &PgPool) -> Result<bool, ApiError> {
    let mut tx = db.begin().await?;
    let Some(row) = sqlx::query(
        "SELECT r.* FROM console_receive_orphans j JOIN console_receive_assignments r USING(task)
         WHERE j.retry_at<=clock_timestamp() ORDER BY j.retry_at,j.task LIMIT 1
         FOR UPDATE OF r SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let done = drain(&mut tx, row.try_get("task")?, &Lease::read(&row)?).await?;
    tx.commit().await?;
    Ok(done)
}
