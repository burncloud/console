//! Build only relative same-origin customer routes.
use super::{Client, Cursor, Fault, Move, Pending, Preference, View};
use crate::client::model::valid_username;
use crate::time::{UnixMillis, UsageWindow, UtcOffset};
use serde_json::json;

pub(super) const LIMIT: usize = 50;

/// A customer intent. Credentials are moved into the outgoing body only.
pub enum Action {
    /// Resolve the current browser session.
    Session,
    /// Authenticate a registered customer.
    Login {
        /// Customer login name.
        username: String,
        /// Private credential moved into the outgoing body.
        password: String,
    },
    /// Enroll a new customer.
    Register {
        /// Customer login name.
        username: String,
        /// Private credential moved into the outgoing body.
        password: String,
    },
    /// Clear local state and invalidate the session.
    Logout,
    /// Read spendable and reserved funds.
    Balance,
    /// Read totals for a local calendar interval.
    Usage {
        /// Calendar interval including today.
        window: UsageWindow,
        /// Unix time in milliseconds.
        now: UnixMillis,
        /// Local offset east of UTC.
        offset: UtcOffset,
    },
    /// Start a new statement query.
    Ledger {
        /// Calendar interval including today.
        window: UsageWindow,
        /// Unix time in milliseconds.
        now: UnixMillis,
        /// Local offset east of UTC.
        offset: UtcOffset,
    },
    /// Fetch the next older statement page.
    NextLedger,
    /// Return to the previous statement page.
    PrevLedger,
    /// Read a zero-based key page.
    Keys(u32),
    /// List all on-sale model and channel pairs with their active prices.
    Prices,
    /// Read the current routing preference.
    Preference,
    /// Save the selected policy after explicit confirmation.
    SetPreference(Preference),
    /// Disable a listed active key after confirming its prefix.
    Disable {
        /// Public identifier from the current page.
        key_id: String,
        /// Eight characters typed by the customer.
        prefix: String,
    },
    /// Issue a new key after confirmation.
    Issue,
    /// Permanently revoke a listed key after confirmation.
    Revoke {
        /// Identifier selected from the current list.
        key_id: String,
        /// Eight characters typed by the customer.
        prefix: String,
    },
}

/// Single request for same-origin fetch. Do not log the body, headers or response.
pub struct Request {
    /// Monotonic completion identifier.
    pub id: u64,
    /// HTTP method.
    pub method: &'static str,
    /// Relative customer path and query.
    pub path: String,
    /// Value for the X-Console-CSRF header when present.
    pub csrf: Option<String>,
    /// JSON request body if required.
    pub body: Option<String>,
}

fn range(window: UsageWindow, now: UnixMillis, offset: UtcOffset) -> Result<Cursor, Fault> {
    let (since, until) = window.range(now, offset).ok_or(Fault::Invalid)?;
    Ok((since.0, until.0))
}

fn encoded_request_id(id: &str) -> Result<String, Fault> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if !(1..=255).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Fault::Invalid);
    }
    let mut encoded = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    Ok(encoded)
}

fn credentials(username: &str, password: &str) -> Result<Option<String>, Fault> {
    if !valid_username(username) || !(10..=256).contains(&password.len()) || password.contains('\0')
    {
        return Err(Fault::Invalid);
    }
    Ok(Some(
        json!({"username":username,"password":password}).to_string(),
    ))
}

impl Client {
    /// Read only the signed-in customer's device offers and task receipts.
    ///
    /// # Errors
    /// A customer session is required.
    pub fn deployment_list(&self) -> Result<Request, Fault> {
        let proof = self.view.session.as_ref().ok_or(Fault::Unauthorized)?;
        Ok(Request {
            id: 0,
            method: "GET",
            path: "/console/v1/deployments".into(),
            csrf: Some(proof.csrf.clone()),
            body: None,
        })
    }

    /// Build one interactive request for a logged-in customer. Never keep the credential in the view.
    ///
    /// # Errors
    /// Reject an absent session, pending action or invalid chat form.
    pub fn chat_request(
        &self,
        key: &str,
        model: &str,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<Request, Fault> {
        if self.busy() {
            return Err(Fault::Busy);
        }
        let proof = self.view.session.as_ref().ok_or(Fault::Unauthorized)?;
        if key.len() != 97
            || model.is_empty()
            || model.len() > 256
            || prompt.trim().is_empty()
            || prompt.len() > 8192
            || !(1..=4096).contains(&max_tokens)
        {
            return Err(Fault::Invalid);
        }
        Ok(Request {
            id: 0,
            path: "/console/v1/play".into(),
            method: "POST",
            csrf: Some(proof.csrf.clone()),
            body: Some(
                json!({"key":key,"model":model,"prompt":prompt,"max_tokens":max_tokens})
                    .to_string(),
            ),
        })
    }

    /// Fetch one settled request by its exact ID across all dates.
    ///
    /// # Errors
    /// Reject a concurrent request, missing authentication or malformed ID.
    pub fn find_request(&mut self, reference: String) -> Result<Request, Fault> {
        if self.busy() {
            return Err(Fault::Busy);
        }
        let proof = self.view.session.as_ref().ok_or(Fault::Unauthorized)?;
        let encoded = encoded_request_id(&reference)?;
        let id = self.sequence.checked_add(1).ok_or(Fault::Invalid)?;
        self.sequence = id;
        self.view.plaintext = None;
        self.view.ledger = super::Ledger::default();
        self.pending = Some(Pending::FindRequest(reference));
        Ok(Request {
            id,
            method: "GET",
            path: format!("/console/v1/ledger?kind=charge&limit=1&request_id={encoded}"),
            csrf: Some(proof.csrf.clone()),
            body: None,
        })
    }

    fn statement(&self, step: Move) -> Result<(String, Pending), Fault> {
        let ((since, until), cursor) = self.view.ledger.bounds(&step)?;
        let suffix = cursor.map_or_else(String::new, |(at, id)| format!("&cursor={at}.{id}"));
        Ok((
            format!("ledger?since={since}&until={until}&limit={LIMIT}{suffix}"),
            Pending::Ledger(step),
        ))
    }

    fn proof(&self, action: &Action) -> Result<Option<String>, Fault> {
        let login = matches!(action, Action::Login { .. } | Action::Register { .. });
        let csrf = if login {
            if self.view.session.is_some() {
                return Err(Fault::Invalid);
            }
            Some("login".to_owned())
        } else {
            self.view.session.as_ref().map(|s| s.csrf.clone())
        };
        if csrf.is_none() && !matches!(action, Action::Session) {
            return Err(Fault::Unauthorized);
        }
        Ok(csrf)
    }
    fn key_target(
        &self,
        key_id: &str,
        prefix: &str,
        disable: bool,
    ) -> Result<(&'static str, &'static str), Fault> {
        if !self
            .keys()
            .iter()
            .any(|k| k.key_id == key_id && k.prefix == prefix && k.status == "active")
        {
            return Err(Fault::Invalid);
        }
        Ok(if disable {
            ("keys/disable", "disabled")
        } else {
            ("keys/revoke", "revoked")
        })
    }
    /// Start one request. Logout drops the private view before network I/O.
    ///
    /// # Errors
    /// Rejects simultaneous requests, missing authentication, invalid credentials,
    /// unconfirmed or stale key targets and unavailable pages.
    pub fn request(&mut self, action: Action) -> Result<Request, Fault> {
        if self.busy() {
            return Err(Fault::Busy);
        }
        let disable = matches!(action, Action::Disable { .. });
        let csrf = self.proof(&action)?;
        let id = self.sequence.checked_add(1).ok_or(Fault::Invalid)?;
        let mut method = "GET";
        let mut body = None;
        let (path, pending) = match action {
            Action::Session => ("session".to_owned(), Pending::Session),
            Action::Login { username, password } => {
                method = "POST";
                body = credentials(&username, &password)?;
                ("session".to_owned(), Pending::Session)
            }
            Action::Register { username, password } => {
                method = "POST";
                body = credentials(&username, &password)?;
                ("register".to_owned(), Pending::Session)
            }
            Action::Logout => {
                method = "DELETE";
                body = Some("{}".to_owned());
                self.view = View::default();
                ("session".to_owned(), Pending::Logout)
            }
            Action::Balance => ("balance".to_owned(), Pending::Balance),
            Action::Usage {
                window,
                now,
                offset,
            } => {
                let (since, until) = range(window, now, offset)?;
                (
                    format!("usage?since={since}&until={until}"),
                    Pending::Usage(window),
                )
            }
            Action::Ledger {
                window,
                now,
                offset,
            } => {
                let bounds = range(window, now, offset)?;
                if self.view.ledger.range != bounds {
                    self.view.ledger = super::Ledger::default();
                }
                self.statement(Move::First(bounds))?
            }
            Action::NextLedger => self.statement(Move::Next)?,
            Action::PrevLedger => self.statement(Move::Previous)?,
            Action::Keys(page) => (format!("keys?page={page}"), Pending::Keys(page)),
            Action::Issue => {
                method = "POST";
                body = Some("{}".to_owned());
                ("keys".to_owned(), Pending::Issue)
            }
            Action::Prices => {
                self.view.prices.clear();
                ("prices".to_owned(), Pending::Prices)
            }
            Action::Preference => {
                self.view.preference = None;
                ("settings/customer-type".to_owned(), Pending::Policy(None))
            }
            Action::SetPreference(value) => {
                if !self.view.preference.is_some_and(|old| old != value) {
                    return Err(Fault::Invalid);
                }
                self.view.preference = None;
                method = "PUT";
                body = Some(json!({"customer_type":value}).to_string());
                (
                    "settings/customer-type".to_owned(),
                    Pending::Policy(Some(value)),
                )
            }
            Action::Disable { key_id, prefix } | Action::Revoke { key_id, prefix } => {
                let (path, status) = self.key_target(&key_id, &prefix, disable)?;
                method = "POST";
                body = Some(json!({"key_id":key_id,"prefix":prefix}).to_string());
                (path.to_owned(), Pending::Deactivate(key_id, status))
            }
        };
        self.sequence = id;
        self.view.plaintext = None;
        self.pending = Some(pending);
        Ok(Request {
            id,
            method,
            path: format!("/console/v1/{path}"),
            csrf,
            body,
        })
    }
    /// Start a Stripe Checkout top-up for the signed-in wallet.
    ///
    /// # Errors
    /// Rejects simultaneous requests, missing authentication and invalid amounts.
    pub fn top_up(&mut self, amount: &str) -> Result<Request, Fault> {
        if self.busy() {
            return Err(Fault::Busy);
        }
        let csrf = self
            .view
            .session
            .as_ref()
            .map(|s| s.csrf.clone())
            .ok_or(Fault::Unauthorized)?;
        let id = self.sequence.checked_add(1).ok_or(Fault::Invalid)?;
        if amount.is_empty()
            || amount.len() > 16
            || !amount.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            return Err(Fault::Invalid);
        }
        self.view.checkout = None;
        self.sequence = id;
        self.view.plaintext = None;
        self.pending = Some(Pending::TopUp);
        Ok(Request {
            id,
            method: "POST",
            path: "/console/v1/payments".to_owned(),
            csrf: Some(csrf),
            body: Some(json!({"amount":amount}).to_string()),
        })
    }
}
