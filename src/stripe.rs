//! Stripe Checkout top-up. Secrets come from the environment. Wallet credit uses the
//! existing Router `credits` path so Billing keeps `(account, credit_id)` idempotency.
use crate::{ApiError, ApiResult, State};
use axum::http::HeaderMap;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::hmac;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    rustls::{
        self,
        pki_types::{CertificateDer, ServerName},
        ClientConfig, RootCertStore,
    },
    TlsConnector,
};

const NANOS_PER_CENT: i64 = 10_000_000;
const MIN_CENTS: i64 = 50;
const MAX_CENTS: i64 = 1_000_000;
const SIGNATURE_TOLERANCE_SECS: i64 = 300;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS console_stripe_payments (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL,
    amount_nanos BIGINT NOT NULL CHECK (amount_nanos > 0),
    amount_cents BIGINT NOT NULL CHECK (amount_cents >= 50),
    session_id TEXT UNIQUE,
    checkout_url TEXT,
    credit_id TEXT UNIQUE,
    status TEXT NOT NULL CHECK (status IN ('created','open','credited','failed')),
    created_at BIGINT NOT NULL DEFAULT console_now_ms(),
    credited_at BIGINT
);
CREATE TABLE IF NOT EXISTS console_stripe_events (
    event_id TEXT PRIMARY KEY,
    payment_id TEXT,
    received_at BIGINT NOT NULL DEFAULT console_now_ms()
);
";

#[derive(Clone)]
pub(crate) struct Stripe {
    secret: Arc<str>,
    webhook_secret: Arc<[u8]>,
    api_host: Arc<str>,
    #[cfg(test)]
    mock: Option<Arc<MockStripe>>,
}

#[cfg(test)]
pub(crate) struct MockStripe {
    pub sessions: std::sync::Mutex<Vec<Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TopUp {
    amount: String,
}

fn invalid() -> ApiError {
    ApiError::new(400, "invalid_request")
}

fn unconfigured() -> ApiError {
    ApiError::new(503, "stripe_unconfigured")
}

fn stripe_unavailable() -> ApiError {
    ApiError::new(502, "stripe_unavailable")
}

pub(crate) fn from_env() -> Result<Option<Stripe>, std::io::Error> {
    let secret = std::env::var("STRIPE_SECRET_KEY").unwrap_or_default();
    let webhook = std::env::var("STRIPE_WEBHOOK_SECRET").unwrap_or_default();
    match (secret.is_empty(), webhook.is_empty()) {
        (true, true) => Ok(None),
        (false, false) => {
            if !(secret.starts_with("sk_live_") || secret.starts_with("sk_test_"))
                || secret.len() < 16
                || secret.len() > 256
                || !webhook.starts_with("whsec_")
                || webhook.len() < 16
                || webhook.len() > 256
                || secret.contains(char::is_whitespace)
                || webhook.contains(char::is_whitespace)
            {
                return Err(std::io::Error::other("invalid Stripe environment"));
            }
            Ok(Some(Stripe {
                secret: secret.into(),
                webhook_secret: webhook.into_bytes().into(),
                api_host: "api.stripe.com".into(),
                #[cfg(test)]
                mock: None,
            }))
        }
        _ => Err(std::io::Error::other(
            "STRIPE_SECRET_KEY and STRIPE_WEBHOOK_SECRET must both be set",
        )),
    }
}

pub(crate) async fn migrate(db: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
    tx.commit().await
}

fn parse_amount(input: &str) -> Result<(i64, i64), ApiError> {
    let (whole, fraction) = match input.split_once('.') {
        Some((_, "")) => return Err(invalid()),
        Some((whole, fraction)) if fraction.len() <= 2 => (whole, fraction),
        Some(_) => return Err(invalid()),
        None => (input, ""),
    };
    if whole.is_empty()
        || whole.len() > 7
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
        || (whole.len() > 1 && whole.starts_with('0'))
    {
        return Err(invalid());
    }
    let dollars: i64 = whole.parse().map_err(|_| invalid())?;
    let cents_part = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().map_err(|_| invalid())? * 10,
        _ => fraction.parse::<i64>().map_err(|_| invalid())?,
    };
    let cents = dollars
        .checked_mul(100)
        .and_then(|n| n.checked_add(cents_part))
        .ok_or_else(invalid)?;
    if !(MIN_CENTS..=MAX_CENTS).contains(&cents) {
        return Err(invalid());
    }
    let nanos = cents.checked_mul(NANOS_PER_CENT).ok_or_else(invalid)?;
    Ok((cents, nanos))
}

fn amount_text(nanos: i64) -> String {
    let cents = nanos / NANOS_PER_CENT;
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn payment_id() -> Result<String, ApiError> {
    let bytes = crate::session::random::<16>()?;
    Ok(format!("pay_{:032x}", u128::from_be_bytes(bytes)))
}

fn credit_id(session_id: &str) -> Result<String, ApiError> {
    if session_id.len() < 8
        || session_id.len() > 80
        || !session_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || !(session_id.starts_with("cs_test_") || session_id.starts_with("cs_live_"))
    {
        return Err(ApiError::new(422, "invalid_stripe_session"));
    }
    Ok(format!("stripe-{session_id}"))
}

fn form_encode(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding(k), urlencoding(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn urlencoding(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn checkout_form(origin: &str, account: &str, payment_id: &str, cents: i64, nanos: i64) -> String {
    form_encode(&[
        ("mode", "payment".into()),
        ("success_url", format!("{origin}/console/?paid=1")),
        ("cancel_url", format!("{origin}/console/?paid=0")),
        ("client_reference_id", account.into()),
        ("metadata[account]", account.into()),
        ("metadata[payment_id]", payment_id.into()),
        ("metadata[amount_nanos]", nanos.to_string()),
        ("line_items[0][quantity]", "1".into()),
        ("line_items[0][price_data][currency]", "usd".into()),
        ("line_items[0][price_data][unit_amount]", cents.to_string()),
        (
            "line_items[0][price_data][product_data][name]",
            "BurnCloud wallet top-up".into(),
        ),
    ])
}

fn native_roots() -> Result<RootCertStore, ApiError> {
    let mut roots = RootCertStore::empty();
    let paths = [
        std::env::var("SSL_CERT_FILE").ok(),
        Some("/etc/ssl/certs/ca-certificates.crt".into()),
        Some("/etc/pki/tls/certs/ca-bundle.crt".into()),
    ];
    let mut loaded = 0usize;
    for path in paths.into_iter().flatten() {
        let Ok(pem) = std::fs::read(&path) else {
            continue;
        };
        for cert in certificates_from_pem(&pem) {
            if roots.add(cert).is_ok() {
                loaded += 1;
            }
        }
        if loaded > 0 {
            break;
        }
    }
    if loaded == 0 {
        return Err(stripe_unavailable());
    }
    Ok(roots)
}

fn certificates_from_pem(pem: &[u8]) -> Vec<CertificateDer<'static>> {
    let Ok(text) = std::str::from_utf8(pem) else {
        return Vec::new();
    };
    let mut certs = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        rest = &rest[start + 27..];
        let Some(end) = rest.find("-----END CERTIFICATE-----") else {
            break;
        };
        let body: String = rest[..end]
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if let Ok(der) = STANDARD.decode(body) {
            certs.push(CertificateDer::from(der));
        }
        rest = &rest[end + 25..];
    }
    certs
}

async fn stripe_post(stripe: &Stripe, path: &str, body: &str, idempotency: &str) -> ApiResult {
    #[cfg(test)]
    if let Some(mock) = &stripe.mock {
        let session = json!({
            "id": format!("cs_test_{idempotency}"),
            "url": format!("https://checkout.stripe.com/c/pay/{idempotency}"),
            "object": "checkout.session"
        });
        mock.sessions.lock().unwrap().push(json!({
            "path": path,
            "body": body,
            "idempotency": idempotency
        }));
        return Ok(session);
    }
    timeout(
        Duration::from_secs(12),
        stripe_https(stripe, path, body, idempotency),
    )
    .await
    .map_err(|_| stripe_unavailable())?
}

async fn stripe_https(stripe: &Stripe, path: &str, body: &str, idempotency: &str) -> ApiResult {
    let roots = native_roots()?;
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .map_err(|_| stripe_unavailable())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let host = stripe.api_host.as_ref();
    let socket = TcpStream::connect((host, 443))
        .await
        .map_err(|_| stripe_unavailable())?;
    let name = ServerName::try_from(host.to_owned()).map_err(|_| stripe_unavailable())?;
    let mut tls = connector
        .connect(name, socket)
        .await
        .map_err(|_| stripe_unavailable())?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nContent-Type: application/x-www-form-urlencoded\r\nIdempotency-Key: {idempotency}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        stripe.secret.as_ref(),
        body.len()
    );
    tls.write_all(request.as_bytes())
        .await
        .map_err(|_| stripe_unavailable())?;
    let mut raw = Vec::new();
    let mut limited = tls.take(256 * 1024);
    limited
        .read_to_end(&mut raw)
        .await
        .map_err(|_| stripe_unavailable())?;
    parse_http_json(&raw)
}

fn parse_http_json(raw: &[u8]) -> ApiResult {
    let text = std::str::from_utf8(raw).map_err(|_| stripe_unavailable())?;
    let (head, body) = text.split_once("\r\n\r\n").ok_or_else(stripe_unavailable)?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(stripe_unavailable)?;
    if !(200..300).contains(&status) {
        return Err(stripe_unavailable());
    }
    let payload = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(body)?
    } else {
        body.to_owned()
    };
    serde_json::from_str(&payload).map_err(|_| stripe_unavailable())
}

fn decode_chunked(body: &str) -> Result<String, ApiError> {
    let mut rest = body;
    let mut out = String::new();
    loop {
        let (size, next) = rest.split_once("\r\n").ok_or_else(stripe_unavailable)?;
        let n = usize::from_str_radix(size.trim(), 16).map_err(|_| stripe_unavailable())?;
        if n == 0 {
            break;
        }
        if next.len() < n + 2 {
            return Err(stripe_unavailable());
        }
        out.push_str(&next[..n]);
        rest = &next[n + 2..];
    }
    Ok(out)
}

pub(crate) async fn create(state: &State, account: &str, body: &[u8]) -> ApiResult {
    let stripe = state.stripe.as_ref().ok_or_else(unconfigured)?;
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let input: TopUp = serde_json::from_slice(body).map_err(|_| invalid())?;
    let (cents, nanos) = parse_amount(input.amount.trim())?;
    let opened: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM balances WHERE account=$1 AND currency='usd')",
    )
    .bind(account)
    .fetch_one(&state.db)
    .await?;
    if !opened {
        return Err(ApiError::new(409, "account_pending"));
    }
    let id = payment_id()?;
    sqlx::query(
        "INSERT INTO console_stripe_payments(id,account,amount_nanos,amount_cents,status)
         VALUES($1,$2,$3,$4,'created')",
    )
    .bind(&id)
    .bind(account)
    .bind(nanos)
    .bind(cents)
    .execute(&state.db)
    .await?;
    let form = checkout_form(&state.origin, account, &id, cents, nanos);
    let session = match stripe_post(stripe, "/v1/checkout/sessions", &form, &id).await {
        Ok(session) => session,
        Err(err) => {
            let _ = sqlx::query("UPDATE console_stripe_payments SET status='failed' WHERE id=$1")
                .bind(&id)
                .execute(&state.db)
                .await;
            return Err(err);
        }
    };
    let session_id = session["id"].as_str().ok_or_else(stripe_unavailable)?;
    let url = session["url"].as_str().ok_or_else(stripe_unavailable)?;
    if !url.starts_with("https://checkout.stripe.com/") {
        return Err(stripe_unavailable());
    }
    credit_id(session_id)?;
    sqlx::query(
        "UPDATE console_stripe_payments SET session_id=$2,checkout_url=$3,status='open' WHERE id=$1",
    )
    .bind(&id)
    .bind(session_id)
    .bind(url)
    .execute(&state.db)
    .await?;
    Ok(json!({
        "payment_id": id,
        "session_id": session_id,
        "checkout_url": url,
        "amount": amount_text(nanos),
        "currency": "USD",
        "status": "open"
    }))
}

pub(crate) async fn status(state: &State, account: &str, query: &str) -> ApiResult {
    let id = query
        .strip_prefix("id=")
        .filter(|v| v.starts_with("pay_") && v.len() == 36)
        .ok_or_else(invalid)?;
    let row = sqlx::query(
        "SELECT id,amount_nanos,status,session_id,credit_id FROM console_stripe_payments
         WHERE id=$1 AND account=$2",
    )
    .bind(id)
    .bind(account)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::new(404, "not_found"))?;
    Ok(json!({
        "payment_id": row.try_get::<String,_>("id")?,
        "amount": amount_text(row.try_get::<i64,_>("amount_nanos")?),
        "currency": "USD",
        "status": row.try_get::<String,_>("status")?,
        "session_id": row.try_get::<Option<String>,_>("session_id")?,
        "credit_id": row.try_get::<Option<String>,_>("credit_id")?,
    }))
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, ApiError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .ok_or_else(|| ApiError::new(400, "invalid_stripe_signature"))?;
    if values.next().is_some() {
        return Err(ApiError::new(400, "ambiguous_header"));
    }
    value
        .to_str()
        .map_err(|_| ApiError::new(400, "invalid_stripe_signature"))
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

pub(crate) fn verify_signature(
    secret: &[u8],
    header: &str,
    payload: &[u8],
    now_secs: i64,
) -> Result<(), ApiError> {
    let mut timestamp = None;
    let mut signatures = Vec::new();
    for part in header.split(',') {
        let Some((key, value)) = part.split_once('=') else {
            return Err(ApiError::new(400, "invalid_stripe_signature"));
        };
        match key {
            "t" => {
                if timestamp.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(ApiError::new(400, "invalid_stripe_signature"));
                }
                timestamp = Some(
                    value
                        .parse::<i64>()
                        .map_err(|_| ApiError::new(400, "invalid_stripe_signature"))?,
                );
            }
            "v1" => signatures.push(value),
            _ => {}
        }
    }
    let timestamp = timestamp.ok_or_else(|| ApiError::new(400, "invalid_stripe_signature"))?;
    if signatures.is_empty() || (now_secs - timestamp).abs() > SIGNATURE_TOLERANCE_SECS {
        return Err(ApiError::new(400, "invalid_stripe_signature"));
    }
    let mut signed = timestamp.to_string().into_bytes();
    signed.push(b'.');
    signed.extend_from_slice(payload);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let mut matched = false;
    for signature in signatures {
        let Some(bytes) = hex_decode(signature) else {
            continue;
        };
        if hmac::verify(&key, &signed, &bytes).is_ok() {
            matched = true;
        }
    }
    if matched {
        Ok(())
    } else {
        Err(ApiError::new(400, "invalid_stripe_signature"))
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) async fn webhook(state: &State, headers: &HeaderMap, body: &[u8]) -> ApiResult {
    let stripe = state.stripe.as_ref().ok_or_else(unconfigured)?;
    verify_signature(
        &stripe.webhook_secret,
        header(headers, "stripe-signature")?,
        body,
        now_secs(),
    )?;
    let event: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let event_id = event["id"]
        .as_str()
        .filter(|id| id.starts_with("evt_") && id.len() <= 96)
        .ok_or_else(invalid)?;
    let kind = event["type"].as_str().unwrap_or("");
    let inserted = sqlx::query(
        "INSERT INTO console_stripe_events(event_id) VALUES($1) ON CONFLICT DO NOTHING",
    )
    .bind(event_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(json!({"received":true,"duplicate":true}));
    }
    if !matches!(
        kind,
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
    ) {
        return Ok(json!({"received":true}));
    }
    let session = &event["data"]["object"];
    if session["payment_status"].as_str() != Some("paid") {
        return Ok(json!({"received":true,"pending":true}));
    }
    apply_paid_session(state, event_id, session).await
}

async fn apply_paid_session(state: &State, event_id: &str, session: &Value) -> ApiResult {
    let session_id = session["id"].as_str().ok_or_else(invalid)?;
    let credit = credit_id(session_id)?;
    let account = session["metadata"]["account"]
        .as_str()
        .or_else(|| session["client_reference_id"].as_str())
        .ok_or_else(invalid)?;
    let payment_id = session["metadata"]["payment_id"]
        .as_str()
        .ok_or_else(invalid)?;
    let nanos = session["metadata"]["amount_nanos"]
        .as_str()
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or_else(invalid)?;
    let cents = session["amount_total"].as_i64().ok_or_else(invalid)?;
    if session["currency"].as_str() != Some("usd")
        || cents.checked_mul(NANOS_PER_CENT) != Some(nanos)
    {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    let row = sqlx::query(
        "SELECT account,amount_nanos,amount_cents,session_id,status,credit_id
         FROM console_stripe_payments WHERE id=$1",
    )
    .bind(payment_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::new(404, "unknown_payment"))?;
    let stored_account: String = row.try_get("account")?;
    let stored_nanos: i64 = row.try_get("amount_nanos")?;
    let stored_cents: i64 = row.try_get("amount_cents")?;
    let stored_session: Option<String> = row.try_get("session_id")?;
    if stored_account != account
        || stored_nanos != nanos
        || stored_cents != cents
        || stored_session.as_deref() != Some(session_id)
    {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    sqlx::query("UPDATE console_stripe_events SET payment_id=$2 WHERE event_id=$1")
        .bind(event_id)
        .bind(payment_id)
        .execute(&state.db)
        .await?;
    if row.try_get::<String, _>("status")? == "credited" {
        return Ok(json!({"received":true,"outcome":"already_applied","credit_id":credit}));
    }
    let opened: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM balances WHERE account=$1 AND currency='usd')",
    )
    .bind(account)
    .fetch_one(&state.db)
    .await?;
    if !opened {
        return Err(ApiError::new(409, "account_pending"));
    }
    let receipt = state
        .credit_relay(json!({
            "account": account,
            "credit_id": credit,
            "amount": {"currency":"USD","minor_units": nanos}
        }))
        .await?;
    if !matches!(
        receipt["outcome"].as_str(),
        Some("applied" | "already_applied")
    ) {
        return Err(ApiError::new(502, "invalid_credit_receipt"));
    }
    sqlx::query(
        "UPDATE console_stripe_payments
         SET status='credited',credit_id=$2,credited_at=console_now_ms()
         WHERE id=$1 AND status<>'credited'",
    )
    .bind(payment_id)
    .bind(&credit)
    .execute(&state.db)
    .await?;
    Ok(json!({
        "received": true,
        "outcome": receipt["outcome"],
        "credit_id": credit
    }))
}

#[cfg(test)]
pub(crate) fn sign_for_test(secret: &[u8], payload: &[u8], timestamp: i64) -> String {
    let mut signed = timestamp.to_string().into_bytes();
    signed.push(b'.');
    signed.extend_from_slice(payload);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let tag = hmac::sign(&key, &signed);
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("t={timestamp},v1={hex}")
}

#[cfg(test)]
impl Stripe {
    pub(crate) fn test(secret: &str, webhook: &str) -> Self {
        Self {
            secret: secret.into(),
            webhook_secret: webhook.as_bytes().to_vec().into(),
            api_host: "api.stripe.com".into(),
            mock: Some(Arc::new(MockStripe {
                sessions: std::sync::Mutex::new(Vec::new()),
            })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database;
    use axum::http::HeaderValue;
    use std::{net::Ipv4Addr, sync::Arc};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::Mutex,
    };

    #[test]
    fn converts_whole_cents_to_usd_nanos() {
        assert_eq!(parse_amount("0.50").unwrap(), (50, 500_000_000));
        assert_eq!(parse_amount("10").unwrap(), (1000, 10_000_000_000));
        assert_eq!(parse_amount("10.5").unwrap(), (1050, 10_500_000_000));
        assert_eq!(parse_amount("10.50").unwrap(), (1050, 10_500_000_000));
        for bad in ["0.49", "0.501", "00.50", ".50", "10.", "-1", "1.234", ""] {
            assert!(parse_amount(bad).is_err(), "{bad}");
        }
        assert_eq!(amount_text(10_500_000_000), "10.50");
    }

    #[test]
    fn verifies_stripe_signatures_and_rejects_tampering() {
        let secret = b"whsec_test_secret_value";
        let payload = br#"{"id":"evt_1"}"#;
        let now = 1_700_000_000;
        let header = sign_for_test(secret, payload, now);
        assert_eq!(verify_signature(secret, &header, payload, now), Ok(()));
        assert!(verify_signature(secret, &header, br#"{"id":"evt_2"}"#, now).is_err());
        assert!(verify_signature(b"whsec_other_secret_value", &header, payload, now).is_err());
        assert!(verify_signature(secret, &header, payload, now + 301).is_err());
        assert!(verify_signature(secret, "t=1,v1=00", payload, now).is_err());
    }

    async fn pool() -> (sqlx::PgPool, test_database::Database) {
        let database = test_database::acquire();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&database.url)
            .await
            .expect("temporary database");
        let schema = format!(
            "stripe_{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE SCHEMA {schema};
             SET search_path TO {schema};
             CREATE FUNCTION console_now_ms() RETURNS bigint LANGUAGE sql STABLE AS $$
                SELECT floor(extract(epoch FROM statement_timestamp())*1000)::bigint
             $$;
             CREATE TABLE balances(account text, currency text, available bigint, held bigint, deposited bigint);"
        )))
        .execute(&pool)
        .await
        .unwrap();
        migrate(&pool).await.unwrap();
        (pool, database)
    }

    async fn mock_relay() -> (u16, Arc<Mutex<Vec<Value>>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let log = log.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let text = String::from_utf8_lossy(&buf[..n]);
                    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
                    let value: Value = serde_json::from_str(body).unwrap_or(json!({}));
                    let mut seen = log.lock().await;
                    let outcome = if seen
                        .iter()
                        .any(|prev| prev["credit_id"] == value["credit_id"])
                    {
                        "already_applied"
                    } else {
                        "applied"
                    };
                    seen.push(value);
                    let payload = json!({"outcome":outcome}).to_string();
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = socket.write_all(reply.as_bytes()).await;
                });
            }
        });
        (port, seen)
    }

    fn paid_event(
        payment_id: &str,
        session_id: &str,
        account: &str,
        nanos: i64,
        cents: i64,
    ) -> Vec<u8> {
        json!({
            "id": format!("evt_{payment_id}"),
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": session_id,
                "payment_status": "paid",
                "currency": "usd",
                "amount_total": cents,
                "client_reference_id": account,
                "metadata": {
                    "account": account,
                    "payment_id": payment_id,
                    "amount_nanos": nanos.to_string()
                }
            }}
        })
        .to_string()
        .into_bytes()
    }

    #[tokio::test]
    async fn checkout_and_repeated_webhook_credit_once() {
        let (db, _guard) = pool().await;
        sqlx::query("INSERT INTO balances VALUES('u_customer','usd',0,0,0)")
            .execute(&db)
            .await
            .unwrap();
        let (port, seen) = mock_relay().await;
        let mut state = crate::test_state(db, false);
        state.port = port;
        state.bearer = "relay-token".into();
        state.stripe = Some(Stripe::test(
            "sk_test_example_key",
            "whsec_test_secret_value",
        ));
        let created = create(&state, "u_customer", br#"{"amount":"10.50"}"#)
            .await
            .unwrap();
        assert_eq!(created["amount"], "10.50");
        assert!(created["checkout_url"]
            .as_str()
            .unwrap()
            .starts_with("https://checkout.stripe.com/"));
        let payment_id = created["payment_id"].as_str().unwrap();
        let session_id = created["session_id"].as_str().unwrap();
        let body = paid_event(payment_id, session_id, "u_customer", 10_500_000_000, 1050);
        let mut headers = HeaderMap::new();
        headers.insert(
            "stripe-signature",
            HeaderValue::from_str(&sign_for_test(
                b"whsec_test_secret_value",
                &body,
                now_secs(),
            ))
            .unwrap(),
        );
        let first = webhook(&state, &headers, &body).await.unwrap();
        assert_eq!(first["outcome"], "applied");
        let second = webhook(&state, &headers, &body).await.unwrap();
        assert_eq!(second["duplicate"], true);
        let replay = paid_event(payment_id, session_id, "u_customer", 10_500_000_000, 1050);
        let mut replay_headers = HeaderMap::new();
        let replay_event = json!({
            "id": "evt_second_delivery",
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": session_id,
                "payment_status": "paid",
                "currency": "usd",
                "amount_total": 1050,
                "client_reference_id": "u_customer",
                "metadata": {
                    "account": "u_customer",
                    "payment_id": payment_id,
                    "amount_nanos": "10500000000"
                }
            }}
        })
        .to_string()
        .into_bytes();
        replay_headers.insert(
            "stripe-signature",
            HeaderValue::from_str(&sign_for_test(
                b"whsec_test_secret_value",
                &replay_event,
                now_secs(),
            ))
            .unwrap(),
        );
        let third = webhook(&state, &replay_headers, &replay_event)
            .await
            .unwrap();
        assert_eq!(third["outcome"], "already_applied");
        let credits = seen.lock().await;
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0]["credit_id"], format!("stripe-{session_id}"));
        assert_eq!(credits[0]["amount"]["minor_units"], 10_500_000_000i64);
        let status = status(&state, "u_customer", &format!("id={payment_id}"))
            .await
            .unwrap();
        assert_eq!(status["status"], "credited");
        let _ = replay;
    }

    #[tokio::test]
    async fn webhook_rejects_bad_signature_before_credit() {
        let (db, _guard) = pool().await;
        let mut state = crate::test_state(db, false);
        state.stripe = Some(Stripe::test(
            "sk_test_example_key",
            "whsec_test_secret_value",
        ));
        let body = br#"{"id":"evt_bad","type":"checkout.session.completed","data":{"object":{}}}"#;
        let mut headers = HeaderMap::new();
        headers.insert(
            "stripe-signature",
            HeaderValue::from_static(
                "t=1,v1=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ),
        );
        let err = webhook(&state, &headers, body).await.unwrap_err();
        assert_eq!(err.kind, "invalid_stripe_signature");
    }
}
