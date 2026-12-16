//! Confirm the resolved hold and its original amount before acknowledging reconciliation.
use super::{field, fields, invalid, reference, ApiError, ApiResult, State, UsdNanos};
use serde_json::{json, Value};

fn backend() -> ApiError {
    ApiError::new(502, "invalid_hold")
}

fn verify_receipt(request: &Value, receipt: &Value) -> Result<(), ApiError> {
    let hold = request["hold"]["hold_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(backend)?;
    if receipt["hold_id"] != hold {
        return Err(backend());
    }
    match request.get("quote") {
        Some(quote) if quote["priced"].is_object() && quote["priced"] == receipt["amount"] => {
            Ok(())
        }
        None if receipt.get("amount").is_none() => Ok(()),
        _ => Err(backend()),
    }
}

struct Pending<'a> {
    kind: &'static str,
    hold: &'a Value,
    confirmed: Option<&'a Value>,
}

impl<'a> Pending<'a> {
    fn parse(row: &'a Value) -> Result<Self, ApiError> {
        let (kind, hold, confirmed) = if let Some(v) = row.get("settle_unfinished") {
            ("settle_unfinished", &v["hold"], Some(&v["amount"]))
        } else if let Some(v) = row.get("usage_unreadable") {
            ("usage_unreadable", v, None)
        } else if let Some(v) = row.get("release_unfinished") {
            ("release_unfinished", v, None)
        } else {
            return Err(backend());
        };
        if hold["amount"]["currency"] != "USD"
            || !hold["amount"]["minor_units"].is_u64()
            || confirmed.is_some_and(|v| v["currency"] != "USD" || !v["minor_units"].is_u64())
        {
            return Err(backend());
        }
        Ok(Self {
            kind,
            hold,
            confirmed,
        })
    }

    fn snapshot(&self) -> Value {
        let h = self.hold;
        json!({"kind":self.kind,"hold_id":h["hold_id"],"request_id":h["request_id"],
            "account":h["account"],"created_at":h["created_at"],"held_nanos":h["amount"]["minor_units"].to_string(),
            "owner":null,"confirmed_nanos": self.confirmed.map(|a|a["minor_units"].to_string())})
    }

    fn payment(&self, input: &Value, path: &str) -> ApiResult {
        match (path, self.kind) {
            ("/holds/release", "usage_unreadable" | "release_unfinished")
                if input["amount_nanos"].is_null() =>
            {
                Ok(json!({"hold":self.hold}))
            }
            ("/holds/settle", "settle_unfinished" | "usage_unreadable") => {
                let raw = field(input, "amount_nanos")?;
                if !raw.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(invalid());
                }
                let amount = UsdNanos(raw.parse::<i64>().map_err(|_| invalid())?);
                let money = amount.wire();
                if let Some(original) = self.confirmed {
                    if original != &money {
                        return Err(ApiError::new(409, "amount_changed"));
                    }
                } else if amount.0 == 0 {
                    return Err(invalid());
                }
                Ok(json!({"hold":self.hold,"quote":{"priced":money}}))
            }
            _ => Err(ApiError::new(409, "wrong_action")),
        }
    }
}

async fn pending(state: &State) -> Result<Vec<Value>, ApiError> {
    let mut data = state.admin("holds", json!({})).await?;
    match data.get_mut("holds").ok_or_else(backend)?.take() {
        Value::Array(rows) => Ok(rows),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            Err(backend())
        }
    }
}

pub(super) async fn list(state: &State) -> ApiResult {
    let mut rows = Vec::new();
    for data in pending(state).await? {
        rows.push(Pending::parse(&data)?.snapshot());
    }
    if !rows.is_empty() {
        let owners: Vec<(i64, String)> = sqlx::query_as(
            "SELECT r.n,CASE WHEN a.status='uncertain' THEN a.reviewer ELSE a.requester END
             FROM jsonb_array_elements($1::jsonb) WITH ORDINALITY r(item,n)
             JOIN console_approvals a
               ON a.request->>'account'=r.item->>'account'
              AND a.request->>'request_id'=r.item->>'request_id'
              AND a.request->>'hold_id'=r.item->>'hold_id'
              AND a.request->>'kind'=r.item->>'kind'
              AND a.request->>'action' IN ('holds/settle','holds/release')
              AND a.status IN ('pending','uncertain')",
        )
        .bind(serde_json::to_string(&rows).map_err(|_| backend())?)
        .fetch_all(&state.db)
        .await?;
        for (n, owner) in owners {
            let index = usize::try_from(n - 1).map_err(|_| backend())?;
            let item = rows.get_mut(index).ok_or_else(backend)?;
            item["owner"] = Value::String(owner);
        }
    }
    Ok(json!({"holds":rows}))
}

pub(super) async fn resolve(state: &State, input: &Value, path: &str) -> ApiResult {
    fields(
        input,
        &[
            "hold_id",
            "account",
            "request_id",
            "kind",
            "amount_nanos",
            "reference",
        ],
    )?;
    reference(input, "reference")?;
    for data in pending(state).await? {
        let record = Pending::parse(&data)?;
        if ["hold_id", "account", "request_id"]
            .iter()
            .all(|k| record.hold[k] == input[k])
            && record.kind == input["kind"]
        {
            let body = record.payment(input, path)?;
            let receipt = state
                .admin(path.trim_start_matches('/'), body.clone())
                .await?;
            verify_receipt(&body, &receipt)?;
            return Ok(json!({"request_id":input["request_id"],"resolved":true}));
        }
    }
    Err(ApiError::new(409, "stale_hold"))
}

pub(super) async fn waiting(state: &State, query: &str) -> ApiResult {
    const WAITING: &str = "SELECT row_to_json(t)::text FROM (
        SELECT h.account, h.request AS request_id, h.created_at, h.amount::text AS held_nanos,
            CASE WHEN a.status='uncertain' THEN a.reviewer ELSE a.requester END AS owner,
            CASE WHEN r.hold_token IS NULL
                AND (c.resolved_amount IS NULL OR (c.resolved_currency='usd' AND c.resolved_amount>=0))
                AND (q.hold_token IS NULL OR (
                    q.hold_token=h.hold_token AND json_typeof(q.payload::json->'amount')='number'
                    AND (q.payload::json->>'amount') ~ '^[0-9]+$'
                    AND (c.resolved_amount IS NULL OR c.resolved_amount::text=q.payload::json->>'amount')))
                THEN coalesce(c.resolved_amount::text,q.payload::json->>'amount')
            END AS confirmed_nanos
        FROM holds h LEFT JOIN hold_settlement_contexts c USING(account,request)
        LEFT JOIN relay_pending_charges q USING(account,request)
        LEFT JOIN relay_pending_releases r USING(account,request)
        LEFT JOIN console_approvals a
          ON a.request->>'account'=h.account AND a.request->>'request_id'=h.request
         AND a.request->>'hold_id'=h.hold_token AND a.request->>'kind'='settle_unfinished'
         AND a.request->>'action'='holds/settle' AND a.status IN ('pending','uncertain')
        WHERE h.state='open' AND h.currency='usd'
            AND (c.resolved_amount IS NOT NULL OR q.hold_token IS NOT NULL)
        ORDER BY h.created_at DESC,h.account,h.request LIMIT 51 OFFSET $1
    ) t";
    let data = super::query::rows(&state.db, WAITING, "waiting", query).await?;
    for row in data["waiting"].as_array().ok_or_else(backend)? {
        let nanos = row["confirmed_nanos"].as_str().ok_or_else(backend)?;
        if nanos.parse::<i64>().is_err() {
            return Err(backend());
        }
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_must_match_hold_and_confirmed_quote() {
        let release = json!({"hold":{"hold_id":"h1"}});
        let released = json!({"hold_id":"h1"});
        let mut settle = release.clone();
        settle["quote"] = json!({"priced":UsdNanos(45).wire()});
        let settled = json!({"hold_id":"h1","amount":UsdNanos(45).wire()});
        assert_eq!(verify_receipt(&release, &released), Ok(()));
        assert_eq!(verify_receipt(&settle, &settled), Ok(()));
        assert_eq!(verify_receipt(&release, &settled), Err(backend()));
        for wrong in [
            Value::Null,
            released,
            json!({"hold_id":"h2","amount":UsdNanos(45).wire()}),
            json!({"hold_id":"h1","amount":UsdNanos(46).wire()}),
            json!({"hold_id":"h1","amount":{"currency":"CNY","minor_units":45}}),
        ] {
            assert_eq!(verify_receipt(&settle, &wrong), Err(backend()));
        }
    }

    #[test]
    fn settlement_preserves_exact_original_amount_and_identity() {
        let hold = json!({"hold_id":"token","amount":UsdNanos(10_000).wire()});
        let row = json!({"settle_unfinished":{"hold":hold,"amount":UsdNanos(21).wire()}});
        let pending = Pending::parse(&row).unwrap();
        assert_eq!(pending.snapshot()["confirmed_nanos"], "21");
        assert!(pending
            .payment(&json!({"amount_nanos":null}), "/holds/release")
            .is_err());
        assert!(pending
            .payment(&json!({"amount_nanos":"22"}), "/holds/settle")
            .is_err());
        let body = pending
            .payment(&json!({"amount_nanos":"21"}), "/holds/settle")
            .unwrap();
        assert_eq!(body["hold"], hold);
        assert_eq!(body["quote"]["priced"], UsdNanos(21).wire());
    }

    #[test]
    fn explicit_nanos_are_never_scaled_or_treated_as_dollars() {
        let row = json!({"usage_unreadable":{"amount":UsdNanos(98_750).wire()}});
        let pending = Pending::parse(&row).unwrap();
        for amount in ["1", "98750"] {
            let result = pending
                .payment(&json!({"amount_nanos":amount}), "/holds/settle")
                .unwrap();
            assert_eq!(
                result["quote"]["priced"]["minor_units"].as_i64(),
                amount.parse().ok()
            );
        }
        for bad in ["-1", "0", "1.0", "1e2", "9223372036854775808"] {
            assert!(pending
                .payment(&json!({"amount_nanos":bad}), "/holds/settle")
                .is_err());
        }
        assert!(pending
            .payment(&json!({"amount":"98750"}), "/holds/settle")
            .is_err());
    }

    #[tokio::test]
    async fn staged_charge_is_visible_once_and_must_match_the_original_hold() {
        let database = crate::test_database::acquire();
        let db = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&database.url)
            .await
            .unwrap();
        let state = crate::test_state(db, true);
        sqlx::raw_sql(r#"
            SET search_path TO pg_temp;
            CREATE TEMP TABLE console_approvals(request jsonb,status text,requester text,reviewer text);
            CREATE TEMP TABLE holds(account text,request text,created_at bigint,amount bigint,hold_token text,state text,currency text);
            CREATE TEMP TABLE hold_settlement_contexts(account text,request text,resolved_currency text,resolved_amount bigint);
            CREATE TEMP TABLE relay_pending_charges(account text,request text,hold_token text,payload text);
            CREATE TEMP TABLE relay_pending_releases(account text,request text,hold_token text);
            INSERT INTO holds VALUES ('a','r',12,7,'private','open','usd'),('b','r',12,7,'other','open','usd');
            INSERT INTO relay_pending_charges VALUES ('a','r','private','{"amount":101,"private_cost":88}');
        "#).execute(&state.db).await.unwrap();
        let visible = waiting(&state, "").await.unwrap();
        assert_eq!(
            visible,
            json!({"waiting":[{"account":"a","request_id":"r","created_at":12,
            "owner":null,"held_nanos":"7","confirmed_nanos":"101"}],"more":false})
        );
        sqlx::query("INSERT INTO hold_settlement_contexts VALUES ('a','r','usd',101)")
            .execute(&state.db)
            .await
            .unwrap();
        assert_eq!(waiting(&state, "page=0").await.unwrap(), visible);
        sqlx::raw_sql(r#"INSERT INTO console_approvals VALUES
            ('{"account":"a","request_id":"r","hold_id":"other","kind":"settle_unfinished","action":"holds/settle"}','pending','wrong',NULL),
            ('{"account":"a","request_id":"r","hold_id":"private","kind":"settle_unfinished","action":"holds/settle"}','pending','maker',NULL)"#)
            .execute(&state.db).await.unwrap();
        let owned = waiting(&state, "").await.unwrap();
        assert_eq!(owned["waiting"].as_array().unwrap().len(), 1);
        assert_eq!(owned["waiting"][0]["owner"], "maker");
        sqlx::query("UPDATE console_approvals SET status='uncertain',reviewer='checker'")
            .execute(&state.db)
            .await
            .unwrap();
        assert_eq!(
            waiting(&state, "").await.unwrap()["waiting"][0]["owner"],
            "checker"
        );
        sqlx::query("UPDATE console_approvals SET status='failed'")
            .execute(&state.db)
            .await
            .unwrap();
        assert_eq!(waiting(&state, "").await.unwrap(), visible);
        for statement in [
            "UPDATE hold_settlement_contexts SET resolved_amount=100",
            "UPDATE hold_settlement_contexts SET resolved_amount=101; UPDATE relay_pending_charges SET hold_token='wrong'",
            "UPDATE relay_pending_charges SET hold_token='private'; INSERT INTO relay_pending_releases VALUES ('a','r','private')"
        ]{
            sqlx::raw_sql(statement).execute(&state.db).await.unwrap();
            assert_eq!(waiting(&state,"").await,Err(backend()));
        }
    }
}
