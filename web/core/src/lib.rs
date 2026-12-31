//! Same-origin API protocol and customer session for the Ratzilla console.
#![forbid(unsafe_code)]
mod model;
pub mod ops_view;
mod request;
use crate::time::UsageWindow;
use model::{Balance, Cursor, Issued, Keys, Session, Statement};
pub use model::{Basis, Entry, KeyInfo, Preference, Price, Usage};
pub use request::{Action, Request};
use serde::Deserialize;
use std::collections::VecDeque;

/// Server error messages and request payloads never appear in this error type.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Fault {
    /// An earlier request is still in flight.
    Busy,
    /// Invalid action, input or request identifier.
    Invalid,
    /// The session expired or authentication failed.
    Unauthorized,
    /// The server rejected the origin, session proof or role.
    Forbidden,
    /// The server request limit was reached.
    RateLimited,
    /// Unexpected HTTP response status.
    Http(u16),
    /// The reply violated the wire contract.
    Protocol,
}

enum Pending {
    Session,
    Logout,
    Balance,
    Usage(UsageWindow),
    Ledger(Move),
    FindRequest(String),
    Keys(u32),
    Issue,
    Deactivate(String, &'static str),
    Prices,
    Policy(Option<Preference>),
    TopUp,
}

#[derive(Default)]
struct Ledger {
    entries: Vec<Entry>,
    range: Cursor,
    previous: VecDeque<Option<Cursor>>,
    start: Option<Cursor>,
    next: Option<Cursor>,
}

enum Move {
    First(Cursor),
    Next,
    Previous,
}

impl Ledger {
    fn accept_lookup(&mut self, id: &str, page: Statement) -> Result<(), Fault> {
        if page.checked_cursor((0, i64::MAX as u64), None)?.is_some()
            || page.entries.len() > 1
            || page
                .entries
                .iter()
                .any(|row| row.kind != "charge" || row.reference != id)
        {
            return Err(Fault::Protocol);
        }
        self.entries = page.entries;
        Ok(())
    }

    fn bounds(&self, step: &Move) -> Result<(Cursor, Option<Cursor>), Fault> {
        match step {
            Move::First(range) => Ok((*range, None)),
            Move::Next => self
                .next
                .map(|n| (self.range, Some(n)))
                .ok_or(Fault::Invalid),
            Move::Previous => self
                .previous
                .back()
                .map(|p| (self.range, *p))
                .ok_or(Fault::Invalid),
        }
    }
    fn apply(&mut self, step: &Move, statement: Statement) -> Result<(), Fault> {
        let (range, start) = self.bounds(step)?;
        let next = statement.checked_cursor(range, start)?;
        if statement.entries.len() > request::LIMIT {
            return Err(Fault::Protocol);
        }
        match step {
            Move::First(_) => self.previous.clear(),
            Move::Next => {
                if self.previous.len() >= 1024 {
                    self.previous.pop_front();
                }
                self.previous.push_back(self.start);
            }
            Move::Previous => {
                self.previous.pop_back();
            }
        }
        self.range = range;
        self.start = start;
        self.next = next;
        self.entries = statement.entries;
        Ok(())
    }
}

fn index(window: UsageWindow) -> usize {
    match window {
        UsageWindow::Today => 0,
        UsageWindow::Last7Days => 1,
        UsageWindow::Last30Days => 2,
    }
}

#[derive(Default)]
struct View {
    session: Option<Session>,
    balance: Option<Balance>,
    usage: [Option<Usage>; 3],
    ledger: Ledger,
    key_page: u32,
    keys: Keys,
    prices: Vec<Price>,
    preference: Option<Preference>,
    plaintext: Option<String>,
    checkout: Option<String>,
}

/// A single in-flight request and an in-memory view. No cookie storage or password cache.
#[derive(Default)]
pub struct Client {
    sequence: u64,
    pending: Option<Pending>,
    view: View,
}

fn decode<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, Fault> {
    serde_json::from_str(body).map_err(|_| Fault::Protocol)
}

impl Client {
    /// Current customer username after successful authentication.
    #[must_use]
    pub fn username(&self) -> Option<&str> {
        self.view.session.as_ref().map(|s| s.username.as_str())
    }
    /// Authenticated customer account identifier for reconciling credits.
    #[must_use]
    pub fn account(&self) -> Option<&str> {
        self.view.session.as_ref().map(|s| s.account.as_str())
    }

    /// Signed spendable balance in USD nanos.
    #[must_use]
    pub fn available(&self) -> Option<i64> {
        self.view.balance.as_ref().map(|b| b.available)
    }
    /// Funds reserved for pending requests in USD nanos.
    #[must_use]
    pub fn held(&self) -> Option<u64> {
        self.view.balance.as_ref().map(|b| b.held)
    }
    /// Last accepted totals for the chosen local window.
    #[must_use]
    pub fn usage(&self, window: UsageWindow) -> Option<&Usage> {
        self.view.usage[index(window)].as_ref()
    }
    /// Last accepted statement page.
    #[must_use]
    pub fn ledger(&self) -> &[Entry] {
        &self.view.ledger.entries
    }
    /// Whether older entries are available.
    #[must_use]
    pub fn has_next(&self) -> bool {
        self.view.ledger.next.is_some()
    }
    /// Whether the previous page cursor is retained.
    #[must_use]
    pub fn has_prev(&self) -> bool {
        !self.view.ledger.previous.is_empty()
    }
    /// Last validated published prices. Cleared when a new lookup starts.
    #[must_use]
    pub fn prices(&self) -> &[Price] {
        &self.view.prices
    }
    /// Current routing preference, unknown before a successful read or after an unconfirmed write.
    #[must_use]
    pub fn preference(&self) -> Option<Preference> {
        self.view.preference
    }
    /// Metadata on the current key page.
    #[must_use]
    pub fn keys(&self) -> &[KeyInfo] {
        &self.view.keys.keys
    }
    /// Zero-based key page number.
    #[must_use]
    pub fn key_page(&self) -> u32 {
        self.view.key_page
    }
    /// Whether the server indicated another key page.
    #[must_use]
    pub fn more_keys(&self) -> bool {
        self.view.keys.has_next
    }
    /// Whether one request is still in progress.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    /// Move the newly issued key out once. Any subsequent request discards it.
    pub fn take_plaintext(&mut self) -> Option<String> {
        self.view.plaintext.take()
    }
    /// Stripe Checkout URL from the last successful top-up request.
    pub fn take_checkout(&mut self) -> Option<String> {
        self.view.checkout.take()
    }
    /// Cancel the outstanding request. A later completion for its id is rejected.
    pub fn abort(&mut self) {
        self.pending = None;
    }
    /// Only cancel the request which encountered the transport error.
    pub fn abort_for(&mut self, id: u64) {
        if self.sequence == id {
            self.abort();
        }
    }
    /// Apply a network completion only to its own request.
    ///
    /// # Errors
    /// Returns a stale-request, authorization, HTTP, or wire-format error.
    pub fn receive_for(&mut self, id: u64, status: u16, body: &str) -> Result<(), Fault> {
        if id != self.sequence {
            return Err(Fault::Invalid);
        }
        self.receive(status, body)
    }
    /// For strictly sequential transports only. Asynchronous clients use `receive_for`.
    ///
    /// # Errors
    /// Rejects unsolicited responses, HTTP failures and invalid wire formats.
    pub fn receive(&mut self, status: u16, body: &str) -> Result<(), Fault> {
        let pending = self.pending.take().ok_or(Fault::Invalid)?;
        match status {
            401 | 403 => {
                self.view = View::default();
                return Err(if status == 401 {
                    Fault::Unauthorized
                } else {
                    Fault::Forbidden
                });
            }
            429 => return Err(Fault::RateLimited),
            200 | 201 => {}
            error => return Err(Fault::Http(error)),
        }
        if body.len() > 1_048_576 {
            return Err(Fault::Protocol);
        }
        match pending {
            Pending::Session => {
                let s: Session = decode(body)?;
                if !s.valid() {
                    return Err(Fault::Protocol);
                }
                self.view = View {
                    session: Some(s),
                    ..View::default()
                };
            }
            Pending::Logout => {
                #[derive(Deserialize)]
                struct Logout {
                    ok: bool,
                }
                if !decode::<Logout>(body)?.ok {
                    return Err(Fault::Protocol);
                }
            }
            Pending::Balance => self.view.balance = Some(decode(body)?),
            Pending::Usage(window) => {
                let value: Usage = decode(body)?;
                if value.unknown_requests > value.requests
                    || value
                        .estimated_requests
                        .is_some_and(|n| n > value.requests - value.unknown_requests)
                {
                    return Err(Fault::Protocol);
                }
                self.view.usage[index(window)] = Some(value);
            }
            Pending::Ledger(step) => self.view.ledger.apply(&step, decode(body)?)?,
            Pending::FindRequest(id) => self.view.ledger.accept_lookup(&id, decode(body)?)?,
            Pending::Keys(page) => {
                let keys: Keys = decode(body)?;
                if keys.keys.len() > 50 || keys.keys.iter().any(|key| !key.valid()) {
                    return Err(Fault::Protocol);
                }
                self.view.key_page = page;
                self.view.keys = keys;
            }
            Pending::Issue => {
                let key: Issued = decode(body)?;
                if !key.valid() {
                    return Err(Fault::Protocol);
                }
                self.view.plaintext = Some(key.plaintext);
            }
            Pending::Prices => self.view.prices = decode::<model::Catalog>(body)?.checked()?,
            Pending::Policy(expected) => {
                let result = decode::<model::Policy>(body)?.customer_type;
                if expected.is_some_and(|p| p != result) {
                    return Err(Fault::Protocol);
                }
                self.view.preference = Some(result);
            }
            Pending::Deactivate(id, expected) => {
                #[derive(Deserialize)]
                struct Revoked {
                    status: String,
                }
                let reply: Revoked = decode(body)?;
                if reply.status != expected {
                    return Err(Fault::Protocol);
                }
                let key = self
                    .view
                    .keys
                    .keys
                    .iter_mut()
                    .find(|k| k.key_id == id)
                    .ok_or(Fault::Invalid)?;
                key.status = reply.status;
            }
            Pending::TopUp => self.accept_checkout(body)?,
        }
        Ok(())
    }
    fn accept_checkout(&mut self, body: &str) -> Result<(), Fault> {
        #[derive(Deserialize)]
        struct Checkout {
            #[serde(rename = "checkout_url")]
            url: String,
            currency: String,
            status: String,
        }
        let reply: Checkout = decode(body)?;
        if reply.currency != "USD"
            || reply.status != "open"
            || !reply.url.starts_with("https://checkout.stripe.com/")
        {
            return Err(Fault::Protocol);
        }
        self.view.checkout = Some(reply.url);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

/// Isolated native operator client. Never linked into the customer WASM target.
#[cfg(not(target_arch = "wasm32"))]
pub mod operations;
