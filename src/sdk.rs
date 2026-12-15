//! Loopback reports and preferences. A session never accepts a customer account override.
#![forbid(unsafe_code)]
mod ledger;
mod reports;
mod transport;
use identity::errors::AccessError;
pub use interfaces::errors::InterfaceError as Error;
use interfaces::{
    model::{BalanceView, EntryPoint, Support},
    ports::ClientSurface,
};
use kernel::model::{AccountId, Currency, CustomerType, KeyId, Money, SignedMoney};
pub use ledger::Statement;
pub use reports::{Dependencies, Health, Official, RelayHealth, StorageHealth};
use serde_json::{json, Value};
use transport::Connection;

type Api<T> = Result<T, Error>;

/// Customer and operator sessions have separate audiences and listeners.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// Customer operations always bind to the authenticated account.
    Customer,
    /// Every operator operation checks the current role server-side.
    Operator,
}

/// Supported entry points for the native reports client.
pub struct Reports;
impl ClientSurface for Reports {
    fn support(&self, entry: EntryPoint) -> impl std::future::Future<Output = Api<Support>> + Send {
        std::future::ready(Ok(
            if matches!(entry, EntryPoint::Cli | EntryPoint::RustSdk) {
                Support::Enabled
            } else {
                Support::Disabled
            },
        ))
    }
}

/// Preserve authorization and rate-limit semantics at the interface boundary.
#[must_use]
pub fn access_error(error: &AccessError) -> Error {
    match error {
        AccessError::Expired => Error::Unauthenticated,
        AccessError::Denied | AccessError::WrongAudience | AccessError::BindingMismatch => {
            Error::Forbidden
        }
        AccessError::Conflict => Error::Conflict,
        AccessError::RateLimited => Error::RateLimited,
        AccessError::Unavailable => Error::Unavailable,
        _ => Error::Disabled,
    }
}

/// A verified session. No secrets are exposed through debug formatting.
pub struct Client {
    conn: Connection,
    account: AccountId,
}

fn text<'a>(v: &'a Value, k: &str) -> Api<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Unavailable)
}

fn amount<T: std::str::FromStr + ToString>(v: &Value, k: &str) -> Api<T> {
    let raw = text(v, k)?;
    raw.parse::<T>()
        .ok()
        .filter(|n| n.to_string() == raw)
        .ok_or(Error::Unavailable)
}

fn balance(v: &Value, currency: Currency) -> Api<BalanceView> {
    if currency != Currency::Usd {
        return Err(Error::InvalidInput);
    }
    Ok(BalanceView::new(
        SignedMoney::new(currency, amount(v, "available")?),
        Money::new(currency, amount(v, "held")?),
    ))
}

impl Client {
    /// Verify login against a pinned leaf certificate, then confirm the server-side session.
    ///
    /// # Errors
    /// An invalid endpoint, transport failure or server rejection returns a typed error.
    pub async fn login(
        site: Site,
        port: u16,
        certificate: Vec<u8>,
        username: &str,
        password: &str,
    ) -> Api<Self> {
        let mut conn = Connection::new(site, port, certificate)?;
        let account = AccountId::new(conn.login(username, password).await?);
        Ok(Self { conn, account })
    }

    /// The authenticated subject, distinct from any report filter.
    #[must_use]
    pub const fn actor(&self) -> &AccountId {
        &self.account
    }

    fn check(&self, site: Site) -> Api<()> {
        if self.conn.site != site {
            return Err(access_error(&AccessError::WrongAudience));
        }
        Ok(())
    }

    /// Read signed available and unsigned held nanounits. USD is the only ledger currency.
    ///
    /// # Errors
    /// Reject unavailable or malformed balances, invalid sessions and unsupported currency.
    pub async fn balance(&self, currency: Currency) -> Api<BalanceView> {
        self.check(Site::Customer)?;
        if currency != Currency::Usd {
            return Err(Error::InvalidInput);
        }
        balance(&self.conn.call("GET", "balance", None).await?, currency)
    }

    /// List key identifiers for a single page. Never expose plaintext or hashes.
    ///
    /// # Errors
    /// Reject malformed identifiers and preserve transport and authorization errors.
    pub async fn keys(&self, page: u32) -> Api<(Vec<KeyId>, bool)> {
        self.check(Site::Customer)?;
        let data = self
            .conn
            .call("GET", &format!("keys?page={page}"), None)
            .await?;
        let ids = data["keys"]
            .as_array()
            .ok_or(Error::Unavailable)?
            .iter()
            .map(|row| {
                let id = text(row, "key_id")?;
                if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return Err(Error::Unavailable);
                }
                Ok(KeyId::new(id.to_owned()))
            })
            .collect::<Api<Vec<_>>>()?;
        Ok((ids, data["has_next"].as_bool().ok_or(Error::Unavailable)?))
    }

    /// Submit one account preference write. No redirects or automatic retry.
    ///
    /// # Errors
    /// Reject wrong audiences, server failures or an unconfirmed preference.
    pub async fn preference(&self, value: CustomerType) -> Api<()> {
        self.check(Site::Customer)?;
        let choice = match value {
            CustomerType::Cheapest => "cheapest",
            CustomerType::Quality => "quality",
            CustomerType::Stable => "stable",
            _ => return Err(Error::InvalidInput),
        };
        let reply = self
            .conn
            .call(
                "PUT",
                "settings/customer-type",
                Some(json!({"customer_type":choice})),
            )
            .await?;
        if reply["customer_type"] != choice {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    /// End this session and discard local credentials.
    ///
    /// # Errors
    /// Return an error if the server could not confirm logout.
    pub async fn logout(self) -> Api<()> {
        if self.conn.call("DELETE", "session", Some(json!({}))).await? != json!({"ok":true}) {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_available_and_unsigned_held_reject_noncanonical_values() {
        let row = json!({"available":"-1","held":"1000000000"});
        let numbers = balance(&row, Currency::Usd).unwrap();
        assert_eq!(numbers.available.minor_units, -1);
        assert_eq!(
            numbers.held.minor_units,
            kernel::model::MINOR_UNITS_PER_MAJOR
        );
        assert_eq!(balance(&row, Currency::Cny), Err(Error::InvalidInput));
        for bad in [
            json!(1.5),
            json!("-1"),
            json!("18446744073709551616"),
            json!("+1"),
        ] {
            assert_eq!(
                balance(&json!({"available":"-1","held":bad}), Currency::Usd),
                Err(Error::Unavailable)
            );
        }
    }
}
