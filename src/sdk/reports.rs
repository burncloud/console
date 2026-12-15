//! Decode bounded projections without forwarding arbitrary server fields.
use super::{amount, text, Api, Client, Error, Site};
use identity::model::AccessRecord;
use kernel::{
    events::ChannelAttemptFailed,
    model::{
        AccountId, ChannelId, Currency, ModelId, Money, Period, PlatformId, RequestId, UnixMillis,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Dependency probes observed by the authenticated operator endpoint.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    /// Wallet storage readable.
    pub wallet: bool,
    /// Key storage readable.
    pub identity: bool,
    /// Relay admin probe confirmed.
    pub relay: bool,
    /// Detailed local observations for each service.
    pub dependencies: Dependencies,
}

/// Independent service probes in the current health sample.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dependencies {
    /// Wallet storage.
    pub wallet: StorageHealth,
    /// Key storage.
    pub identity: StorageHealth,
    /// Accounting entries.
    pub ledger: StorageHealth,
    /// Catalog entries.
    pub catalog: StorageHealth,
    /// Gateway and pricing service.
    pub relay: RelayHealth,
}

/// Liveness and storage readability are separate observations.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StorageHealth {
    /// A trivial database query succeeded.
    pub alive: bool,
    /// The service table is readable.
    pub database: bool,
}

/// Independent gateway probes.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RelayHealth {
    /// Public health check succeeded.
    pub alive: bool,
    /// Pricing review data is available.
    pub price_reviews: bool,
}

/// Original official quote for one exact platform and model.
pub struct Official {
    /// Price per million uncached input tokens.
    pub input: Money,
    /// Price per million cached input tokens.
    pub cached: Money,
    /// Price per million output tokens.
    pub output: Money,
    /// Start of validity in UTC milliseconds.
    pub effective: UnixMillis,
}

fn at(v: &Value, key: &str) -> Api<UnixMillis> {
    v[key]
        .as_u64()
        .map(UnixMillis::new)
        .ok_or(Error::Unavailable)
}

fn window(p: Period) -> Api<Value> {
    if p.start >= p.end || p.end.0 - p.start.0 > 31 * 86_400_000 {
        return Err(Error::InvalidInput);
    }
    Ok(json!({"since_ms":p.start.0,"until_ms":p.end.0}))
}

fn checked_rows(v: &Value, p: Period) -> Api<Vec<(&Value, UnixMillis)>> {
    v["items"]
        .as_array()
        .filter(|r| r.len() <= 500)
        .ok_or(Error::Unavailable)?
        .iter()
        .map(|row| {
            let time = at(row, "at")?;
            if time < p.start || time >= p.end {
                return Err(Error::Unavailable);
            }
            Ok((row, time))
        })
        .collect()
}

impl Client {
    /// Read present dependency health. An unknown response is never healthy.
    ///
    /// # Errors
    /// Reject incomplete probes or an unauthorized session.
    pub async fn health(&self) -> Api<Health> {
        self.check(Site::Operator)?;
        let value = self.conn.call("GET", "health", None).await?;
        serde_json::from_value(value).map_err(|_| Error::Unavailable)
    }

    /// Query completed access decisions, retaining the HTTP outcome beside the audit ID.
    ///
    /// # Errors
    /// Reject inaccessible, incomplete or out-of-window records.
    pub async fn audit(&self, p: Period) -> Api<Vec<(AccessRecord, u16)>> {
        self.check(Site::Operator)?;
        let response = self
            .conn
            .call("POST", "reports/audit", Some(window(p)?))
            .await?;
        checked_rows(&response, p)?
            .into_iter()
            .map(|(row, time)| {
                let status = row["status"]
                    .as_u64()
                    .and_then(|s| u16::try_from(s).ok())
                    .filter(|v| (200..600).contains(v))
                    .ok_or(Error::Unavailable)?;
                let optional = |key: &str| match row.get(key) {
                    Some(Value::Null) => Ok(None),
                    Some(Value::String(s)) => Ok(Some(s.clone())),
                    _ => Err(Error::Unavailable),
                };
                Ok((
                    AccessRecord::new(
                        optional("actor")?,
                        optional("target")?.map(AccountId::new),
                        text(row, "action")?.into(),
                        status < 300,
                        time,
                        text(row, "audit_id")?.into(),
                    ),
                    status,
                ))
            })
            .collect()
    }

    /// Deliver one minimal event per recorded remote failure, preserving equal triples.
    ///
    /// # Errors
    /// Reject incomplete or unauthorized result sets before invoking the consumer.
    pub async fn failures(
        &self,
        account: &AccountId,
        p: Period,
        mut deliver: impl FnMut(ChannelAttemptFailed<'_>),
    ) -> Api<()> {
        self.check(Site::Operator)?;
        let mut body = window(p)?;
        body["account"] = json!(account.0);
        let response = self
            .conn
            .call("POST", "reports/failures", Some(body))
            .await?;
        let events = checked_rows(&response, p)?
            .into_iter()
            .map(|(row, time)| {
                Ok((
                    RequestId::new(text(row, "request")?.into()),
                    ChannelId::new(text(row, "channel")?.into()),
                    time,
                ))
            })
            .collect::<Api<Vec<_>>>()?;
        for (request, channel, time) in events {
            deliver(ChannelAttemptFailed::new(&request, &channel, time));
        }
        Ok(())
    }

    /// Find the most recent official quote at the provided millisecond, with exact keys.
    ///
    /// # Errors
    /// Reject inconsistent currencies, substitutions, malformed amounts and access failures.
    pub async fn official(
        &self,
        platform: &PlatformId,
        model: &ModelId,
        time: UnixMillis,
    ) -> Api<Option<Official>> {
        self.check(Site::Operator)?;
        let body = json!({"platform":platform.0,"model":model.0,"at_ms":time.0});
        let response = self
            .conn
            .call("POST", "reports/official", Some(body))
            .await?;
        let value = response.get("price").ok_or(Error::Unavailable)?;
        if value.is_null() {
            return Ok(None);
        }
        let effective = at(value, "effective_at")?;
        if effective > time || value["platform"] != platform.0 || value["model"] != model.0 {
            return Err(Error::Unavailable);
        }
        let currency = match text(value, "currency")? {
            "USD" => Currency::Usd,
            "CNY" => Currency::Cny,
            _ => return Err(Error::Unavailable),
        };
        let price = |key| Ok(Money::new(currency, amount(value, key)?));
        Ok(Some(Official {
            input: price("input")?,
            cached: price("cached")?,
            output: price("output")?,
            effective,
        }))
    }
}
