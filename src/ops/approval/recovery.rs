//! Explicit recovery of a durably claimed order. No background retry or editable payload.
//! The connection owns a session lock across the durable claim, HTTP result and final update.
//! Discard it if a cancelled future could return a locked session to the pool.
//! Funding debits have no account ID. Compare the complete multiset for this reference,
//! including credits made by other accounts using the same account-scoped credit ID.
//! Billing writes debit/credit pairs in order. Compare both legs, including the key, currency,
//! time and the complete original pricing basis. A zero-valued pair has no ledger rows.
//! The exact original order is retried only on an explicit second-person request.
//! Even a lost reply can be resolved by independently reading the committed journal.
use super::{apply, field, uncertain, ApiError, State, UsdNanos};
use serde_json::Value;
use sqlx::{pool::PoolConnection, Connection, PgConnection, PgPool, Postgres};

pub(super) struct Lease {
    pub(super) conn: PoolConnection<Postgres>,
    id: i64,
    clean: bool,
}

impl Lease {
    pub(super) async fn acquire(pool: &PgPool, id: i64) -> Result<Self, ApiError> {
        let mut lease = Self {
            conn: pool.acquire().await?,
            id,
            clean: false,
        };
        let locked:bool = sqlx::query_scalar(
            "SELECT pg_try_advisory_lock(hashtextextended('bc.approval.'||'console_approvals'::regclass::oid::text,$1))"
        ).bind(id).fetch_one(&mut *lease.conn).await?;
        if !locked {
            lease.clean = true;
            return Err(ApiError::new(409, "approval_busy"));
        }
        Ok(lease)
    }

    pub(super) async fn release(mut self) -> Result<(), ApiError> {
        self.clean = sqlx::query_scalar(
            "SELECT pg_advisory_unlock(hashtextextended('bc.approval.'||'console_approvals'::regclass::oid::text,$1))"
        ).bind(self.id).fetch_one(&mut *self.conn).await?;
        if self.clean {
            Ok(())
        } else {
            Err(uncertain())
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.clean {
            self.conn.close_on_drop();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Evidence {
    Posted,
    Open,
    Confirmed,
}

const CREDIT: &str = "
    WITH all_credits AS (SELECT account,currency,amount,at FROM credits WHERE credit_id=$2),
    expected AS (
        SELECT account AS owner,'available'::text AS kind,'credit'::text AS side,currency,amount,at
        FROM all_credits
        UNION ALL SELECT NULL,'funding','debit',currency,amount,at FROM all_credits
    ), actual AS (
        SELECT account_id,account_kind,direction,currency,amount,at
        FROM entries WHERE reference_kind='credit' AND reference=$2
    ), mismatch AS (
        (TABLE expected EXCEPT ALL TABLE actual) UNION ALL (TABLE actual EXCEPT ALL TABLE expected)
    )
    SELECT EXISTS (SELECT 1 FROM all_credits WHERE account=$1),
           EXISTS (SELECT 1 FROM all_credits WHERE account=$1 AND currency='usd' AND amount=$3),
           NOT EXISTS (TABLE mismatch)
           AND EXISTS (SELECT 1 FROM balances WHERE account=$1 AND currency='usd')
           AND NOT EXISTS (SELECT 1 FROM entries WHERE reference_kind='credit' AND reference=$2
              AND (entry_key IS NOT NULL OR basis_id IS NOT NULL))";

async fn credit(conn: &mut PgConnection, input: &Value) -> Result<Evidence, ApiError> {
    let (exists, exact, valid): (bool, bool, bool) = sqlx::query_as(CREDIT)
        .bind(field(input, "account")?)
        .bind(field(input, "credit_id")?)
        .bind(UsdNanos::parse(field(input, "amount")?)?.0)
        .fetch_one(conn)
        .await?;
    match (exists, exact, valid) {
        (true, true, true) => Ok(Evidence::Posted),
        (false, false, true) => Ok(Evidence::Open),
        _ => Err(uncertain()),
    }
}

const LINES: &str = "
    SELECT e.account_kind, e.direction, e.amount, e.at,
           COALESCE(e.entry_key=h.hold_key AND e.currency='usd' AND
               ((e.account_id=h.account AND e.account_kind IN ('available','held'))
                OR (e.account_id IS NULL AND e.account_kind='revenue')),false),
           CASE WHEN e.basis_id IS NULL THEN false
                WHEN (to_jsonb(b)-'id')=(to_jsonb(original)-'id') THEN true END
    FROM holds h
    JOIN entries e ON e.reference=h.request AND e.reference_kind='request'
        AND (e.account_id=h.account OR e.entry_key=h.hold_key)
    LEFT JOIN hold_settlement_contexts c ON c.account=h.account AND c.request=h.request
    LEFT JOIN settlement_bases original ON original.id=c.basis_id
    LEFT JOIN settlement_bases b ON b.id=e.basis_id
    WHERE h.account=$1 AND h.request=$2 ORDER BY e.id LIMIT 7";

type Line = (String, String, i64, i64, bool, Option<bool>);

fn pair(
    lines: &mut &[Line],
    from: &str,
    to: &str,
    amount: i64,
    priced: bool,
) -> Result<(), ApiError> {
    if amount == 0 {
        return Ok(());
    }
    let [debit, credit, tail @ ..] = *lines else {
        return Err(uncertain());
    };
    if debit.0 != from
        || credit.0 != to
        || debit.1 != "debit"
        || credit.1 != "credit"
        || debit.3 != credit.3
        || [debit, credit]
            .iter()
            .any(|row| row.2 != amount || !row.4 || row.5 != Some(priced))
    {
        return Err(uncertain());
    }
    *lines = tail;
    Ok(())
}

const HOLD: &str = "
    SELECT h.state,h.amount,c.resolved_amount,r.hold_token IS NOT NULL
    FROM holds h
    LEFT JOIN hold_settlement_contexts c USING(account,request)
    LEFT JOIN relay_pending_releases r USING(account,request)
    LEFT JOIN relay_pending_charges q USING(account,request)
    WHERE h.account=$1 AND h.request=$2 AND h.hold_token=$3 AND h.currency='usd'
      AND EXISTS (SELECT 1 FROM balances b WHERE b.account=h.account AND b.currency=h.currency)
      AND (NOT $4 OR EXISTS (SELECT 1 FROM settlement_bases WHERE id=c.basis_id))
      AND q.hold_token IS NULL
      AND (r.hold_token IS NULL OR (h.state='open' AND r.hold_token=h.hold_token))
      AND ((c.resolved_amount IS NULL AND c.resolved_currency IS NULL)
           OR (c.resolved_amount IS NOT NULL AND c.resolved_currency='usd'))";

async fn hold(conn: &mut PgConnection, input: &Value) -> Result<Evidence, ApiError> {
    let account = field(input, "account")?;
    let request = field(input, "request_id")?;
    let settle = input["action"] == "holds/settle";
    let (status, held, resolved, releasing): (String, i64, Option<i64>, bool) =
        sqlx::query_as(HOLD)
            .bind(account)
            .bind(request)
            .bind(field(input, "hold_id")?)
            .bind(settle)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(uncertain)?;
    let lines: Vec<Line> = sqlx::query_as(LINES)
        .bind(account)
        .bind(request)
        .fetch_all(conn)
        .await?;
    let mut remaining = lines.as_slice();
    pair(&mut remaining, "available", "held", held, false)?;
    let expected = if settle {
        Some(
            field(input, "amount_nanos")?
                .parse::<i64>()
                .map_err(|_| uncertain())?,
        )
    } else {
        None
    };
    let evidence = match (status.as_str(), expected) {
        ("open", _) if !remaining.is_empty() => return Err(uncertain()),
        ("open", _) => {
            if settle && input["kind"] == "usage_unreadable" && !releasing && resolved == expected {
                return Ok(Evidence::Confirmed);
            }
            let compatible = match field(input, "kind")? {
                "usage_unreadable" => !releasing && resolved.is_none(),
                "release_unfinished" => releasing && resolved.is_none(),
                "settle_unfinished" => !releasing && resolved == expected,
                _ => false,
            };
            if !compatible {
                return Err(uncertain());
            }
            Evidence::Open
        }
        ("released", None) if resolved.is_none() => {
            pair(&mut remaining, "held", "available", held, false)?;
            Evidence::Posted
        }
        ("settled", Some(price)) if resolved == expected => {
            if price > held {
                pair(&mut remaining, "available", "held", price - held, true)?;
            }
            pair(&mut remaining, "held", "revenue", price, true)?;
            if held > price {
                pair(&mut remaining, "held", "available", held - price, true)?;
            }
            Evidence::Posted
        }
        _ => return Err(uncertain()),
    };
    if remaining.is_empty() {
        Ok(evidence)
    } else {
        Err(uncertain())
    }
}

pub(super) async fn inspect(conn: &mut PgConnection, input: &Value) -> Result<Evidence, ApiError> {
    let mut tx = conn.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let evidence = if input["action"] == "credits" {
        credit(&mut tx, input).await?
    } else {
        hold(&mut tx, input).await?
    };
    tx.commit().await?;
    Ok(evidence)
}

pub(super) fn retry(input: &Value, evidence: Evidence) -> Value {
    let mut body = input.clone();
    if evidence == Evidence::Confirmed {
        body["kind"] = Value::String("settle_unfinished".to_owned());
    }
    body
}

pub(super) async fn reconcile(
    state: &State,
    conn: &mut PgConnection,
    input: &Value,
    can_retry: bool,
) -> Result<(), ApiError> {
    let evidence = inspect(conn, input).await.map_err(|_| uncertain())?;
    if evidence == Evidence::Posted {
        return Ok(());
    }
    if !can_retry {
        return Err(ApiError::new(403, "requester_forbidden"));
    }
    let _attempt = apply(state, conn, retry(input, evidence)).await;
    if inspect(conn, input).await.map_err(|_| uncertain())? != Evidence::Posted {
        return Err(uncertain());
    }
    Ok(())
}
