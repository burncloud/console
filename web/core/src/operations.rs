//! A separate operator origin and cookie jar are mandatory. No gateway token is used.
mod management;
use crate::client::{decode, model::Session, Fault};
pub use management::{KeyChange, Period};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default, Eq)]
struct Witness(Arc<()>);

impl PartialEq for Witness {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Single synchronous exchange. Pin the operator HTTPS origin and never follow redirects.
pub trait Transport {
    /// Send one request with the operator cookie jar. Do not retry writes or log credentials.
    ///
    /// # Errors
    /// Return a fault when request delivery or response retrieval failed.
    fn send(
        &mut self,
        method: &str,
        path: &str,
        csrf: &str,
        body: Option<&str>,
    ) -> Result<(u16, String), Fault>;
}

/// Privileged account profiles. Only the bootstrap owner may assign a non-owner profile.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Bootstrap administrator.
    Owner,
    /// Account and key administration.
    Support,
    /// Read-only oversight.
    Auditor,
    /// Listing and price decisions.
    Catalog,
    /// Two-party financial operations.
    Finance,
    /// Inactive identity.
    Disabled,
}

/// Server-issued operator record. A version cannot be replaced by a client-selected number.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    #[serde(skip)]
    witness: Witness,
    account: String,
    username: String,
    profile: Profile,
    enabled: bool,
    revision: i64,
}

impl Operator {
    /// Public login name.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }
    /// Current role.
    #[must_use]
    pub const fn profile(&self) -> Profile {
        self.profile
    }
    /// Version used to reject concurrent grants.
    #[must_use]
    pub const fn revision(&self) -> i64 {
        self.revision
    }
    /// Unique operator identifier.
    #[must_use]
    pub fn account(&self) -> &str {
        &self.account
    }
    fn valid(&self) -> bool {
        identity(&self.account, &self.username)
            && (self.profile == Profile::Owner) == (self.account == "ops_admin")
            && (self.profile != Profile::Disabled) == self.enabled
            && self.revision > 0
    }
}

fn named(id: &str) -> bool {
    id.strip_prefix("ops_").is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

fn identity(id: &str, user: &str) -> bool {
    (id == "ops_admin" && user == "admin")
        || (named(id)
            && user.strip_prefix("ops.").is_some_and(|s| {
                (1..=32).contains(&s.len())
                    && s.as_bytes()[0].is_ascii_alphanumeric()
                    && s.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)
                    })
            }))
}

fn valid_id(id: &str) -> bool {
    !id.starts_with('0')
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<i64>().is_ok_and(|n| n > 0)
}

fn field(v: &str) -> bool {
    !v.is_empty() && v.len() <= 512 && v.trim() == v && !v.chars().any(char::is_control)
}

fn reference(v: &str) -> bool {
    (1..=96).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:/".contains(&b))
}

fn amount(v: &str) -> bool {
    let (integer, fraction) = match v.split_once('.') {
        Some((_, "")) => return false,
        Some(pair) => pair,
        None => (v, ""),
    };
    (1..=10).contains(&integer.len())
        && fraction.len() <= 9
        && integer
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
        && format!("{integer}{fraction:0<9}")
            .parse::<i64>()
            .is_ok_and(|n| n > 0)
}

/// Immutable business data read back by the reviewer.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", deny_unknown_fields)]
pub enum Funding {
    /// Local customer credit, in decimal USD.
    #[serde(rename = "credits")]
    Credit {
        /// Registered customer account.
        account: String,
        /// Idempotent credit identifier.
        credit_id: String,
        /// Exact positive decimal USD with at most nine fractional digits.
        amount: String,
    },
    /// Settlement against the original hold.
    #[serde(rename = "holds/settle")]
    Settlement {
        /// Customer account.
        account: String,
        /// Original request.
        request_id: String,
        /// Original hold.
        hold_id: String,
        /// Source hold classification.
        kind: String,
        /// Independent receipt reference.
        reference: String,
        /// Exact decimal integer in USD nanos.
        amount_nanos: String,
    },
    /// Release of the original hold.
    #[serde(rename = "holds/release")]
    Release {
        /// Customer account.
        account: String,
        /// Original request.
        request_id: String,
        /// Original hold.
        hold_id: String,
        /// Source hold classification.
        kind: String,
        /// Independent receipt reference.
        reference: String,
        /// Release must serialize an explicit null.
        amount_nanos: (),
    },
}

impl Funding {
    fn valid(&self) -> bool {
        match self {
            Self::Credit {
                account,
                credit_id,
                amount: usd,
            } => field(account) && reference(credit_id) && amount(usd),
            Self::Settlement {
                account,
                request_id,
                hold_id,
                kind,
                reference: receipt,
                amount_nanos: n,
            } => {
                [account, request_id, hold_id].into_iter().all(|s| field(s))
                    && reference(receipt)
                    && matches!(kind.as_str(), "usage_unreadable" | "settle_unfinished")
                    && n.bytes().all(|b| b.is_ascii_digit())
                    && n.parse::<i64>()
                        .is_ok_and(|v| v > 0 || (v == 0 && kind == "settle_unfinished"))
            }
            Self::Release {
                account,
                request_id,
                hold_id,
                kind,
                reference: receipt,
                ..
            } => {
                [account, request_id, hold_id].into_iter().all(|s| field(s))
                    && reference(receipt)
                    && matches!(kind.as_str(), "usage_unreadable" | "release_unfinished")
            }
        }
    }
}

/// Explicit action on an order read back from the server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Execute the pending order.
    Confirm,
    /// Close without execution.
    Reject,
    /// Reconcile the original identifier, without changing any business field.
    Recover,
}

/// Current immutable order snapshot. Only issued by the approved server.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    #[serde(skip)]
    witness: Witness,
    id: String,
    requester: String,
    reviewer: Option<String>,
    status: String,
    created_at: u64,
    reviewed_at: Option<u64>,
    request: Funding,
}
impl Approval {
    /// Original decision identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Original order supplied for human verification.
    #[must_use]
    pub const fn request(&self) -> &Funding {
        &self.request
    }
    /// Current approval state.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }
    /// Originating account.
    #[must_use]
    pub fn requester(&self) -> &str {
        &self.requester
    }
    /// Account which recorded a decision, if present.
    #[must_use]
    pub fn reviewer(&self) -> Option<&str> {
        self.reviewer.as_deref()
    }
    fn valid(&self) -> bool {
        let valid = |s: &str| s == "ops_admin" || named(s);
        valid_id(&self.id)
            && valid(&self.requester)
            && self.request.valid()
            && i64::try_from(self.created_at).is_ok()
            && match self.status.as_str() {
                "pending" => self.reviewer.is_none() && self.reviewed_at.is_none(),
                "applied" | "rejected" | "uncertain" | "failed" => {
                    self.reviewer()
                        .is_some_and(|r| valid(r) && r != self.requester)
                        && self.reviewed_at.is_some_and(|ms| i64::try_from(ms).is_ok())
                }
                _ => false,
            }
    }
}

/// Page of orders sorted by descending id.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Orders {
    /// At most 50 entries.
    pub approvals: Vec<Approval>,
    /// A subsequent page is available.
    pub more: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: String,
    status: String,
}

/// Authenticated, strictly sequential native client for the operator site only.
pub struct Ops<T> {
    io: T,
    actor: String,
    csrf: String,
    directory: Vec<Operator>,
    reviewed_page: Vec<Approval>,
}

fn checked((status, body): (u16, String)) -> Result<String, Fault> {
    match status {
        200 if body.len() <= 1_048_576 => Ok(body),
        200 => Err(Fault::Protocol),
        401 => Err(Fault::Unauthorized),
        403 => Err(Fault::Forbidden),
        429 => Err(Fault::RateLimited),
        code => Err(Fault::Http(code)),
    }
}

impl<T: Transport> Ops<T> {
    /// Authenticate one operator with an unused transport. Do not reuse the customer transport.
    ///
    /// # Errors
    /// Rejects an unexpected identity, customer session or invalid CSRF proof.
    pub fn login(mut io: T, username: &str, password: &str) -> Result<Self, Fault> {
        let body = json!({"username":username,"password":password}).to_string();
        let s: Session = decode(&checked(io.send(
            "POST",
            "/ops/v1/session",
            "login",
            Some(&body),
        )?)?)?;
        if s.role != "admin"
            || !identity(&s.account, &s.username)
            || !s.username.eq_ignore_ascii_case(username)
            || s.csrf.len() != 43
            || !s
                .csrf
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(Fault::Protocol);
        }
        Ok(Self {
            io,
            actor: s.account,
            csrf: s.csrf,
            directory: Vec::new(),
            reviewed_page: Vec::new(),
        })
    }
    fn exchange<R: serde::de::DeserializeOwned>(
        &mut self,
        path: &str,
        payload: Option<Value>,
    ) -> Result<R, Fault> {
        if self.csrf.is_empty() {
            return Err(Fault::Unauthorized);
        }
        let method = if payload.is_some() { "POST" } else { "GET" };
        let wire = payload.map(|v| v.to_string());
        let raw = checked(self.io.send(
            method,
            &format!("/ops/v1/{path}"),
            &self.csrf,
            wire.as_deref(),
        )?);
        if raw == Err(Fault::Unauthorized) {
            self.csrf.clear();
        }
        decode(&raw?)
    }

    /// Log out and consume the local session even when the response is lost.
    ///
    /// # Errors
    /// The server failed to confirm logout.
    pub fn logout(mut self) -> Result<(), Fault> {
        let v: Value = decode(&checked(self.io.send(
            "DELETE",
            "/ops/v1/session",
            &self.csrf,
            Some("{}"),
        )?)?)?;
        if v == json!({"ok":true}) {
            Ok(())
        } else {
            Err(Fault::Protocol)
        }
    }

    /// Retrieve the versioned operator directory.
    ///
    /// # Errors
    /// Requires owner authorization and one unambiguous owner.
    pub fn operators(&mut self) -> Result<Vec<Operator>, Fault> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Data {
            operators: Vec<Operator>,
        }
        self.directory.clear();
        let data: Data = self.exchange("operators", None)?;
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        if data.operators.len() > 33
            || data
                .operators
                .iter()
                .any(|op| !op.valid() || !ids.insert(&op.account) || !names.insert(&op.username))
            || !data.operators.iter().any(|o| o.profile == Profile::Owner)
        {
            return Err(Fault::Protocol);
        }
        self.directory.clone_from(&data.operators);
        Ok(data.operators)
    }

    /// Use the latest directory or a successful grant from this session.
    /// Sending a grant invalidates the previous directory even on timeout.
    ///
    /// # Errors
    /// Rejects changes to the owner, no-op changes or a stale revision.
    pub fn grant(&mut self, prior: &Operator, profile: Profile) -> Result<Operator, Fault> {
        if !self.directory.contains(prior)
            || !prior.valid()
            || self.actor != "ops_admin"
            || prior.profile == Profile::Owner
            || prior.profile == profile
            || profile == Profile::Owner
            || prior.revision == i64::MAX
        {
            return Err(Fault::Invalid);
        }
        self.directory.clear();
        let value = json!({"account":prior.account,"profile":profile,"revision":prior.revision});
        let op: Operator = self.exchange("operators/profile", Some(value))?;
        if !op.valid()
            || op.account != prior.account
            || op.username != prior.username
            || op.profile != profile
            || op.revision != prior.revision + 1
        {
            return Err(Fault::Protocol);
        }
        self.directory.push(op.clone());
        Ok(op)
    }

    /// Submit exactly one order. Caller must reconcile any uncertain outcome before retrying.
    ///
    /// # Errors
    /// Invalid input, transport errors and malformed receipts are reported without a retry.
    pub fn submit(&mut self, request: &Funding) -> Result<String, Fault> {
        if !request.valid() {
            return Err(Fault::Invalid);
        }
        let raw = serde_json::to_value(request).map_err(|_| Fault::Invalid)?;
        let r: Receipt = self.exchange("approvals/request", Some(raw))?;
        if !valid_id(&r.id) || r.status != "pending" {
            return Err(Fault::Protocol);
        }
        Ok(r.id)
    }

    /// Read the original decision fields for independent review.
    ///
    /// # Errors
    /// Rejects malformed rows or ambiguous identifiers.
    pub fn orders(&mut self, page: u32) -> Result<Orders, Fault> {
        self.reviewed_page.clear();
        let result: Orders = self.exchange(&format!("approvals?page={page}"), None)?;
        let mut ids = std::collections::BTreeSet::new();
        if result.approvals.len() > 50
            || result
                .approvals
                .iter()
                .any(|a| !a.valid() || !ids.insert(&a.id))
        {
            return Err(Fault::Protocol);
        }
        self.reviewed_page.clone_from(&result.approvals);
        Ok(result)
    }

    /// Use the most recent page fetched by this session.
    /// Sending a decision invalidates the page even on timeout.
    /// Submit only the immutable order id. After timeout, read back the original order.
    ///
    /// # Errors
    /// No self-approval, stale decisions, payload replacement or automatic recovery.
    pub fn decide(&mut self, order: &Approval, decision: Decision) -> Result<(), Fault> {
        let (action, before, after) = match decision {
            Decision::Confirm => ("confirm", "pending", "applied"),
            Decision::Reject => ("reject", "pending", "rejected"),
            Decision::Recover => ("recover", "uncertain", "applied"),
        };
        if !self.reviewed_page.contains(order)
            || !order.valid()
            || order.requester == self.actor
            || order.status != before
        {
            return Err(Fault::Invalid);
        }
        self.reviewed_page.clear();
        let r: Receipt =
            self.exchange(&format!("approvals/{action}"), Some(json!({"id":order.id})))?;
        if r.id != order.id || r.status != after {
            return Err(Fault::Protocol);
        }
        Ok(())
    }
}

/// Operator report selected from a fixed allowlist. Pages are zero based.
#[derive(Clone, Copy)]
pub enum Report {
    /// Account status and balance.
    Accounts(u32),
    /// Key metadata and current limits.
    Keys(u32),
    /// Published and unpublished model mappings.
    Catalog(u32),
    /// Selling prices and review candidates.
    Prices(u32),
    /// Posted entries.
    Ledger(u32),
    /// Operator audit events.
    Audit(u32),
    /// Pending holds.
    Holds,
    /// Receipts waiting for settlement.
    Waiting(u32),
    /// Current service health.
    Health,
    /// Health observations.
    History(u32),
    /// Revenue and traffic. Days must be 1, 7 or 30.
    Stats {
        /// Number of days.
        days: u8,
        /// Page number.
        page: u32,
    },
}

impl<T: Transport> Ops<T> {
    /// Read a statistics page scoped by account, channel and model. Empty fields mean all.
    ///
    /// # Errors
    /// Reject invalid identifiers and unsupported windows before any request.
    pub fn statistics(&mut self, days: u8, page: u32, scope: [&str; 3]) -> Result<Value, Fault> {
        if !matches!(days, 1 | 7 | 30) {
            return Err(Fault::Invalid);
        }
        let mut path = format!("stats?days={days}&page={page}");
        for (name, value) in ["account", "channel", "model"].into_iter().zip(scope) {
            if value.is_empty() {
                continue;
            }
            if value.len() > 256
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b))
            {
                return Err(Fault::Invalid);
            }
            path.push('&');
            path.push_str(name);
            path.push('=');
            path.push_str(value);
        }
        let v: Value = self.exchange(&path, None)?;
        let ok = ["traffic", "revenue"]
            .iter()
            .all(|k| v[k].as_array().is_some_and(|rows| rows.len() <= 50))
            && v["more"].is_boolean();
        ok.then_some(v).ok_or(Fault::Protocol)
    }

    /// Read a bounded operator report. The caller must validate row fields before acting on them.
    ///
    /// # Errors
    /// Propagates access errors, unsupported windows and malformed report envelopes.
    pub fn report(&mut self, kind: Report) -> Result<Value, Fault> {
        let (path, field, page) = match kind {
            Report::Accounts(n) => ("accounts", "accounts", n),
            Report::Keys(n) => ("keys", "keys", n),
            Report::Catalog(n) => ("catalog", "catalog", n),
            Report::Prices(n) => ("prices", "prices", n),
            Report::Ledger(n) => ("ledger", "ledger", n),
            Report::Audit(n) => ("audit", "audit", n),
            Report::Waiting(n) => ("holds/waiting", "waiting", n),
            Report::History(n) => ("health/history", "history", n),
            Report::Holds => {
                let v: Value = self.exchange("holds", None)?;
                return v["holds"].is_array().then_some(v).ok_or(Fault::Protocol);
            }
            Report::Health => {
                let v: Value = self.exchange("health", None)?;
                return ["wallet", "identity", "relay"]
                    .iter()
                    .all(|k| v[k].is_boolean())
                    .then_some(v)
                    .ok_or(Fault::Protocol);
            }
            Report::Stats { days, page } => {
                return self.statistics(days, page, [""; 3]);
            }
        };
        let data: Value = self.exchange(&format!("{path}?page={page}"), None)?;
        let ok = data[field].as_array().is_some_and(|rows| rows.len() <= 50)
            && data["more"].is_boolean();
        ok.then_some(data).ok_or(Fault::Protocol)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    struct Pipe(VecDeque<(&'static str, u16, Value)>);
    impl Transport for Pipe {
        fn send(
            &mut self,
            method: &str,
            path: &str,
            csrf: &str,
            body: Option<&str>,
        ) -> Result<(u16, String), Fault> {
            let (expected, status, value) = self.0.pop_front().unwrap();
            assert_eq!(path, format!("/ops/v1/{expected}"));
            assert_eq!(method == "GET", body.is_none());
            if expected == "session" {
                assert_eq!(csrf, "login");
            } else {
                assert_eq!(csrf, "C".repeat(43));
            }
            if matches!(
                expected,
                "approvals/confirm" | "approvals/recover" | "approvals/reject"
            ) {
                assert_eq!(body, Some(r#"{"id":"1"}"#));
            }
            Ok((status, value.to_string()))
        }
    }
    fn admin() -> Value {
        json!({"account":"ops_admin","username":"admin","role":"admin","csrf":"C".repeat(43)})
    }
    fn open(events: Vec<(&'static str, u16, Value)>) -> Ops<Pipe> {
        let mut calls = VecDeque::from(events);
        calls.push_front(("session", 200, admin()));
        Ops::login(Pipe(calls), "admin", "test-only-1").unwrap()
    }
    fn order() -> Value {
        json!({"id":"1","status":"pending","requester":format!("ops_{}","a".repeat(32)),"reviewer":null,"created_at":1,"reviewed_at":null,
        "request":{"action":"credits","account":"a","credit_id":"c","amount":"1.000000001"}})
    }
    #[test]
    fn rejects_customer_session_and_ambiguous_orders() {
        let mut s = admin();
        s["role"] = json!("customer");
        assert!(matches!(
            Ops::login(
                Pipe(VecDeque::from([("session", 200, s)])),
                "admin",
                "test-only-1"
            ),
            Err(Fault::Protocol)
        ));
        for x in [json!([order(), order()]), json!([{}])] {
            let mut ops = open(vec![(
                "approvals?page=0",
                200,
                json!({"approvals":x,"more":false}),
            )]);
            assert!(matches!(ops.orders(0), Err(Fault::Protocol)));
        }
    }
    #[test]
    fn confirmation_is_by_id_and_timeouts_do_not_repeat() {
        let mut ops = open(vec![
            (
                "approvals?page=0",
                200,
                json!({"approvals":[order()],"more":false}),
            ),
            ("approvals/confirm", 503, json!({})),
        ]);
        let orders = ops.orders(0).unwrap();
        let current = &orders.approvals[0];
        assert_eq!(ops.decide(current, Decision::Recover), Err(Fault::Invalid));
        assert_eq!(
            ops.decide(current, Decision::Confirm),
            Err(Fault::Http(503))
        );
        assert_eq!(ops.decide(current, Decision::Confirm), Err(Fault::Invalid));
        assert!(ops.io.0.is_empty());
    }
    #[test]
    fn decisions_require_the_current_sessions_untouched_snapshot() {
        let page = |v| {
            (
                "approvals?page=0",
                200,
                json!({"approvals":[v],"more":false}),
            )
        };
        let mut larger = order();
        larger["request"]["amount"] = json!("2000");
        let mut a = open(vec![page(order())]);
        let mut b = open(vec![
            page(larger.clone()),
            page(larger.clone()),
            (
                "approvals/confirm",
                200,
                json!({"id":"1","status":"applied"}),
            ),
        ]);
        let cheap = a.orders(0).unwrap();
        let stale = b.orders(0).unwrap();
        assert_eq!(
            b.decide(&cheap.approvals[0], Decision::Confirm),
            Err(Fault::Invalid)
        );
        let latest = b.orders(0).unwrap();
        let forged: Approval = serde_json::from_value(larger).unwrap();
        let mut changed = latest.approvals[0].clone();
        changed.created_at += 1;
        for invalid in [&stale.approvals[0], &forged, &changed] {
            assert_eq!(b.decide(invalid, Decision::Confirm), Err(Fault::Invalid));
        }
        b.decide(&latest.approvals[0], Decision::Confirm).unwrap();
        assert_eq!(
            b.decide(&latest.approvals[0], Decision::Confirm),
            Err(Fault::Invalid)
        );
        assert!(b.io.0.is_empty());
    }

    #[test]
    fn grants_require_the_current_sessions_directory() {
        let named = json!({"account":format!("ops_{}","a".repeat(32)), "username":"ops.staff","profile":"auditor","enabled":true,"revision":1});
        let directory = (
            "operators",
            200,
            json!({"operators":[
            {"account":"ops_admin","username":"admin","profile":"owner","enabled":true,"revision":1},named]}),
        );
        let mut a = open(vec![directory.clone()]);
        let mut b = open(vec![directory, ("operators/profile", 503, json!({}))]);
        let other = a.operators().unwrap();
        let local = b.operators().unwrap();
        assert!(matches!(
            b.grant(&other[1], Profile::Support),
            Err(Fault::Invalid)
        ));
        assert!(matches!(
            b.grant(&local[1], Profile::Support),
            Err(Fault::Http(503))
        ));
        assert!(matches!(
            b.grant(&local[1], Profile::Support),
            Err(Fault::Invalid)
        ));
        assert!(b.io.0.is_empty());
    }
    #[test]
    fn approval_checks_actor_and_release_requires_null() {
        let mut o = order();
        o["requester"] = json!("ops_admin");
        let mut ops = open(vec![(
            "approvals?page=1",
            200,
            json!({"approvals":[o],"more":false}),
        )]);
        let orders = ops.orders(1).unwrap();
        assert_eq!(
            ops.decide(&orders.approvals[0], Decision::Confirm),
            Err(Fault::Invalid)
        );
        let release = json!({"action":"holds/release","account":"a","request_id":"r","hold_id":"h","kind":"usage_unreadable","reference":"e","amount_nanos":null});
        let parsed: Funding = serde_json::from_value(release.clone()).unwrap();
        assert!(parsed.valid());
        for invalid in [json!("0"), json!(0)] {
            let mut bad = release.clone();
            bad["amount_nanos"] = invalid;
            assert!(serde_json::from_value::<Funding>(bad).is_err());
        }
        for input in [
            "0",
            "-1",
            ".4",
            "20.",
            "123.0000000001",
            "9223372036.854775808",
            "1e-9",
            "4\n",
        ] {
            assert!(!amount(input));
        }
        assert!(amount("9223372036.854775807"));
    }

    #[test]
    fn report_rejects_unapproved_ranges_and_malformed_envelopes() {
        let mut ops = open(vec![
            ("health", 200, json!({"wallet":true})),
            ("keys?page=0", 401, json!({})),
        ]);
        assert_eq!(
            ops.report(Report::Stats { days: 2, page: 0 }),
            Err(Fault::Invalid)
        );
        assert_eq!(ops.report(Report::Health), Err(Fault::Protocol));
        assert_eq!(ops.report(Report::Keys(0)), Err(Fault::Unauthorized));
        assert_eq!(ops.report(Report::Audit(0)), Err(Fault::Unauthorized));
    }
}
