//! Wire amounts are decimal integer strings. PostgreSQL NULL denotes unknown usage.
use crate::client::Fault;
use serde::{de::Error, Deserialize, Deserializer};

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn positive<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let s = String::deserialize(d)?;
    if !digits(&s) {
        return Err(D::Error::custom("unsigned integer required"));
    }
    s.parse().map_err(D::Error::custom)
}

fn signed<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let s = String::deserialize(d)?;
    if !digits(s.strip_prefix('-').unwrap_or(&s)) {
        return Err(D::Error::custom("signed integer required"));
    }
    s.parse().map_err(D::Error::custom)
}

fn optional<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    struct Count(#[serde(deserialize_with = "positive")] u64);
    Ok(Option::<Count>::deserialize(d)?.map(|count| count.0))
}

#[derive(Deserialize)]
pub(super) struct Session {
    pub account: String,
    pub username: String,
    pub role: String,
    pub csrf: String,
}

impl Session {
    pub fn valid(&self) -> bool {
        self.role == "customer"
            && self
                .account
                .strip_prefix("u_")
                .is_some_and(|id| hex(id, 32))
            && valid_username(&self.username)
            && self.csrf.len() == 43
            && self
                .csrf
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    }
}

pub(super) fn valid_username(name: &str) -> bool {
    (3..=96).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
}

#[derive(Deserialize)]
pub(super) struct Balance {
    #[serde(deserialize_with = "signed")]
    pub available: i64,
    #[serde(deserialize_with = "positive")]
    pub held: u64,
    #[serde(deserialize_with = "positive", rename = "deposited")]
    _deposited: u64,
}

/// Totals for one local calendar interval. Counts exclude unknown measurements.
#[derive(Deserialize)]
pub struct Usage {
    /// Absolute value in USD nanos.
    #[serde(deserialize_with = "positive")]
    pub amount: u64,
    /// Number of settled charges.
    pub requests: u64,
    /// Charges missing a token measurement.
    pub unknown_requests: u64,
    /// Local token estimates. Absent on older servers.
    pub estimated_requests: Option<u64>,
    /// Uncached input tokens.
    #[serde(deserialize_with = "positive")]
    pub input_tokens: u64,
    /// Cache hits in tokens.
    #[serde(deserialize_with = "positive")]
    pub cached_input_tokens: u64,
    /// Generated tokens.
    #[serde(deserialize_with = "positive")]
    pub output_tokens: u64,
}

/// Actual selling prices frozen for the request, in USD nanos per million tokens.
#[derive(Deserialize)]
pub struct Basis {
    /// Historical price version.
    pub version: String,
    /// Uncached input rate.
    #[serde(deserialize_with = "positive")]
    pub input: u64,
    /// Effective cached input rate after applying the billing fallback.
    #[serde(deserialize_with = "positive")]
    pub cached_input: u64,
    /// Output rate.
    #[serde(deserialize_with = "positive")]
    pub output: u64,
}

/// A credit or a settled debit in USD nanos. Time is UTC milliseconds.
#[derive(Deserialize)]
pub struct Entry {
    /// Posting time in Unix milliseconds.
    pub at: u64,
    /// Either a credit or a charge.
    pub kind: String,
    /// Credit or request identifier.
    pub reference: String,
    /// Absolute value in USD nanos.
    #[serde(deserialize_with = "positive")]
    pub amount: u64,
    /// None for funding or unknown usage. True denotes a local BPE estimate.
    pub estimated: Option<bool>,
    /// Charged model when known.
    pub model: Option<String>,
    /// Missing on credits and historical records without a price snapshot.
    pub basis: Option<Basis>,
    /// Uncached input tokens.
    #[serde(deserialize_with = "optional")]
    pub input_tokens: Option<u64>,
    /// Cache hits in tokens.
    #[serde(deserialize_with = "optional")]
    pub cached_input_tokens: Option<u64>,
    /// Generated tokens.
    #[serde(deserialize_with = "optional")]
    pub output_tokens: Option<u64>,
    status: String,
}

impl Entry {
    fn valid(&self) -> bool {
        match (self.kind.as_str(), self.status.as_str()) {
            ("credit", "posted") => {
                self.model.is_none()
                    && self.basis.is_none()
                    && self.input_tokens.is_none()
                    && self.cached_input_tokens.is_none()
                    && self.output_tokens.is_none()
            }
            ("charge", "settled") => true,
            _ => false,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Statement {
    pub entries: Vec<Entry>,
    pub next_cursor: Option<String>,
}

pub(super) type Cursor = (u64, u64);

impl Statement {
    pub fn checked_cursor(
        &self,
        range: Cursor,
        start: Option<Cursor>,
    ) -> Result<Option<Cursor>, Fault> {
        let (since, until) = range;
        let mut latest = start.map_or(until, |c| c.0);
        for row in &self.entries {
            if !row.valid() || !(since..until).contains(&row.at) || row.at > latest {
                return Err(Fault::Protocol);
            }
            latest = row.at;
        }
        let Some(cursor) = &self.next_cursor else {
            return Ok(None);
        };
        let (at, id) = cursor.split_once('.').ok_or(Fault::Protocol)?;
        if !digits(at) || !digits(id) || self.entries.is_empty() {
            return Err(Fault::Protocol);
        }
        let value: Cursor = (
            at.parse().map_err(|_| Fault::Protocol)?,
            id.parse().map_err(|_| Fault::Protocol)?,
        );
        if value.0 != latest || value.1 == 0 || start.is_some_and(|s| value >= s) {
            return Err(Fault::Protocol);
        }
        Ok(Some(value))
    }
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn matches_id(id: &str, prefix: &str) -> bool {
    hex(id, 32) && prefix.len() == 8 && id.starts_with(prefix)
}

/// Public key metadata. Never contains the secret half of the key.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyInfo {
    /// Public identifier used for revocation.
    pub key_id: String,
    /// First eight characters of the key identifier.
    pub prefix: String,
    /// Current state of the key.
    pub status: String,
    /// Creation time in Unix milliseconds.
    pub created_at: u64,
}

impl KeyInfo {
    pub(super) fn valid(&self) -> bool {
        matches_id(&self.key_id, &self.prefix)
            && matches!(self.status.as_str(), "active" | "disabled" | "revoked")
    }
}

#[derive(Deserialize, Default)]
pub(super) struct Keys {
    pub keys: Vec<KeyInfo>,
    pub has_next: bool,
}

#[derive(Deserialize)]
pub(super) struct Issued {
    pub key_id: String,
    pub prefix: String,
    pub plaintext: String,
}

impl Issued {
    pub fn valid(&self) -> bool {
        matches_id(&self.key_id, &self.prefix)
            && self
                .plaintext
                .split_once('.')
                .is_some_and(|(id, secret)| id == self.key_id && hex(secret, 64))
    }
}

/// Public sale price in USD nanos per million tokens.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    /// Published model identifier.
    pub model: String,
    /// Sales channel for this rate.
    pub channel: String,
    /// Rate for uncached input tokens.
    #[serde(deserialize_with = "positive")]
    pub input: u64,
    /// Actual rate for cache hits.
    #[serde(deserialize_with = "positive")]
    pub cached_input: u64,
    /// True when cache hits are charged at the ordinary input rate.
    pub cached_fallback: bool,
    /// Rate for generated tokens.
    #[serde(deserialize_with = "positive")]
    pub output: u64,
    /// First effective UTC millisecond.
    pub effective_at: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    pub prices: Vec<Price>,
}

impl Catalog {
    pub fn checked(self) -> Result<Vec<Price>, Fault> {
        let mut items = std::collections::BTreeSet::new();
        for p in &self.prices {
            let fields_ok = [&p.model, &p.channel].iter().all(|v| {
                !v.is_empty()
                    && v.len() <= 512
                    && v.trim() == v.as_str()
                    && !v.chars().any(char::is_control)
            });
            if !fields_ok
                || !(1..=p.input).contains(&p.cached_input)
                || (p.cached_fallback && p.cached_input != p.input)
                || p.output == 0
                || [p.input, p.output, p.effective_at]
                    .iter()
                    .any(|v| i64::try_from(*v).is_err())
                || !items.insert((&p.model, &p.channel))
            {
                return Err(Fault::Protocol);
            }
        }
        Ok(self.prices)
    }
}

/// Customer routing policy selected for subsequent requests.
#[derive(Deserialize, serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Preference {
    /// Prefer the lowest cost.
    Cheapest,
    /// Prefer a stable service.
    Stable,
    /// Prefer higher quality.
    Quality,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub customer_type: Preference,
}
