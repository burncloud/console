//! One bounded customer statement. Reject truncation instead of reporting partial totals.
use super::{amount, text, Api, Client, Error, Site};
use kernel::model::{CreditId, Currency, Money, Period, RequestId, UnixMillis};
use std::collections::HashMap;

/// Separate namespaces retain a credit and charge even when their reference text matches.
pub struct Statement {
    /// Posted funding in the current customer's account.
    pub credits: HashMap<CreditId, Money>,
    /// Completed charges in the same account.
    pub charges: HashMap<RequestId, Money>,
}

impl Client {
    /// Read one complete statement with at most 200 rows.
    ///
    /// # Errors
    /// Reject invalid ranges, duplicates, incomplete pages and inconsistent rows.
    pub async fn statement(&self, p: Period) -> Api<Statement> {
        self.check(Site::Customer)?;
        if p.start >= p.end {
            return Err(Error::InvalidInput);
        }
        let path = format!("ledger?since={}&until={}&limit=200", p.start.0, p.end.0);
        let view = self.conn.call("GET", &path, None).await?;
        if !view
            .get("next_cursor")
            .is_some_and(serde_json::Value::is_null)
        {
            return Err(Error::Unavailable);
        }
        let mut result = Statement {
            credits: HashMap::new(),
            charges: HashMap::new(),
        };
        for row in view["entries"].as_array().ok_or(Error::Unavailable)? {
            let at = UnixMillis::new(row["at"].as_u64().ok_or(Error::Unavailable)?);
            let money = Money::new(Currency::Usd, amount(row, "amount")?);
            let id = text(row, "reference")?.to_owned();
            let prior = match (text(row, "kind")?, text(row, "status")?) {
                ("credit", "posted") => result.credits.insert(CreditId::new(id), money),
                ("charge", "settled") => result.charges.insert(RequestId::new(id), money),
                _ => return Err(Error::Unavailable),
            };
            if prior.is_some() || at < p.start || at >= p.end {
                return Err(Error::Unavailable);
            }
        }
        Ok(result)
    }
}
