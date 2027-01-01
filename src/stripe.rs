//! Stripe Checkout wallet payments.
use crate::{ApiError, ApiResult, State};
use axum::http::HeaderMap;
use ring::hmac;
use rustls::pki_types::pem::PemObject;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{
    rustls::{
        self,
        pki_types::{CertificateDer, ServerName},
        ClientConfig, RootCertStore,
    },
    TlsConnector,
};

const NANOS_PER_CENT: i64 = 10_000_000;
const MIN_CENTS: i64 = 100;
const MAX_CENTS: i64 = 1_000_000;
const SIGNATURE_TOLERANCE_SECS: i64 = 300;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS console_stripe_payments (
    id TEXT PRIMARY KEY, account TEXT NOT NULL,
    amount_nanos BIGINT NOT NULL CHECK (amount_nanos > 0),
    amount_cents BIGINT NOT NULL CHECK (amount_cents >= 100),
    session_id TEXT UNIQUE, checkout_url TEXT, credit_id TEXT UNIQUE,
    status TEXT NOT NULL CHECK (status IN ('created','open','credited','failed')),
    created_at BIGINT NOT NULL DEFAULT console_now_ms(), credited_at BIGINT);
CREATE TABLE IF NOT EXISTS console_stripe_alerts (
    minute BIGINT NOT NULL, reason TEXT NOT NULL,
    seen_at BIGINT NOT NULL DEFAULT console_now_ms(), PRIMARY KEY(minute,reason));
CREATE TABLE IF NOT EXISTS console_stripe_events (
    event_id TEXT PRIMARY KEY, payment_id TEXT,
    received_at BIGINT NOT NULL DEFAULT console_now_ms());
";

#[derive(Clone)]
pub(crate) struct Stripe {
    secret: Arc<str>,
    webhook_secret: Arc<[u8]>,
    api_host: Arc<str>,
    #[cfg(test)]
    mock: bool,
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
            let key_ok = (secret.starts_with("sk_live_") || secret.starts_with("sk_test_"))
                && (16..=256).contains(&secret.len())
                && !secret.contains(char::is_whitespace);
            let hook_ok = webhook.starts_with("whsec_")
                && (16..=256).contains(&webhook.len())
                && !webhook.contains(char::is_whitespace);
            if !key_ok || !hook_ok {
                return Err(std::io::Error::other("invalid Stripe environment"));
            }
            Ok(Some(Stripe {
                secret: secret.into(),
                webhook_secret: webhook.into_bytes().into(),
                api_host: "api.stripe.com".into(),
                #[cfg(test)]
                mock: false,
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
        _ => fraction.parse().map_err(|_| invalid())?,
    };
    let cents = dollars
        .checked_mul(100)
        .and_then(|n| n.checked_add(cents_part))
        .ok_or_else(invalid)?;
    if !(MIN_CENTS..=MAX_CENTS).contains(&cents) {
        return Err(invalid());
    }
    Ok((
        cents,
        cents.checked_mul(NANOS_PER_CENT).ok_or_else(invalid)?,
    ))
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
    if !(8..=80).contains(&session_id.len())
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
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn checkout_form(origin: &str, account: &str, payment_id: &str, cents: i64, nanos: i64) -> String {
    form_encode(&[
        ("mode", "payment".into()),
        (
            "success_url",
            format!("{origin}/console/?paid=1&id={payment_id}"),
        ),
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
    for path in [
        std::env::var("SSL_CERT_FILE").ok(),
        Some("/etc/ssl/certs/ca-certificates.crt".into()),
        Some("/etc/pki/tls/certs/ca-bundle.crt".into()),
    ]
    .into_iter()
    .flatten()
    {
        let Ok(pem) = std::fs::read(&path) else {
            continue;
        };
        roots.add_parsable_certificates(CertificateDer::pem_slice_iter(&pem).flatten());
        if !roots.is_empty() {
            return Ok(roots);
        }
    }
    Err(stripe_unavailable())
}

async fn stripe_post(stripe: &Stripe, path: &str, body: &str, idempotency: &str) -> ApiResult {
    #[cfg(test)]
    if stripe.mock {
        let _ = (path, body);
        return Ok(json!({
            "id": format!("cs_test_{idempotency}"),
            "livemode":false, "object":"checkout.session", "mode":"payment",
            "url": format!("https://checkout.stripe.com/c/pay/{idempotency}")
        }));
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
    #[allow(deprecated, reason = "ring remains the crate TLS provider")]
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
    let tls = connector
        .connect(name, socket)
        .await
        .map_err(|_| stripe_unavailable())?;
    let (mut client, connection) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
            .await
            .map_err(|_| stripe_unavailable())?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let request = axum::http::Request::post(path)
        .header("host", host)
        .header("authorization", format!("Bearer {}", stripe.secret))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("idempotency-key", idempotency)
        .body(axum::body::Body::from(body.to_owned()))
        .map_err(|_| stripe_unavailable())?;
    let response = client
        .send_request(request)
        .await
        .map_err(|_| stripe_unavailable())?;
    if !response.status().is_success() {
        return Err(stripe_unavailable());
    }
    let bytes = axum::body::to_bytes(axum::body::Body::new(response.into_body()), 256 * 1024)
        .await
        .map_err(|_| stripe_unavailable())?;
    serde_json::from_slice(&bytes).map_err(|_| stripe_unavailable())
}

async fn wallet_open(db: &PgPool, account: &str) -> Result<(), ApiError> {
    let opened: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM balances WHERE account=$1 AND currency='usd')",
    )
    .bind(account)
    .fetch_one(db)
    .await?;
    opened
        .then_some(())
        .ok_or_else(|| ApiError::new(409, "account_pending"))
}

pub(crate) async fn create(state: &State, account: &str, body: &[u8]) -> ApiResult {
    let stripe = state.stripe.as_ref().ok_or_else(unconfigured)?;
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let input: TopUp = serde_json::from_slice(body).map_err(|_| invalid())?;
    let (cents, nanos) = parse_amount(input.amount.trim())?;
    wallet_open(&state.db, account).await?;
    let id = payment_id()?;
    sqlx::query("INSERT INTO console_stripe_payments(id,account,amount_nanos,amount_cents,status) VALUES($1,$2,$3,$4,'created')")
        .bind(&id).bind(account).bind(nanos).bind(cents).execute(&state.db).await?;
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
    let url = session["url"]
        .as_str()
        .filter(|u| u.starts_with("https://checkout.stripe.com/"))
        .ok_or_else(stripe_unavailable)?;
    credit_id(session_id)?;
    if !matches_checkout(stripe, &session) {
        return Err(stripe_unavailable());
    }
    sqlx::query("UPDATE console_stripe_payments SET session_id=$2,checkout_url=$3,status='open' WHERE id=$1")
        .bind(&id).bind(session_id).bind(url).execute(&state.db).await?;
    Ok(
        json!({"payment_id":id,"session_id":session_id,"checkout_url":url,"amount":amount_text(nanos),"currency":"USD","status":"open"}),
    )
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
    Ok(
        json!({"payment_id":row.try_get::<String,_>("id")?,"amount":amount_text(row.try_get::<i64,_>("amount_nanos")?),"currency":"USD","status":row.try_get::<String,_>("status")?,"session_id":row.try_get::<Option<String>,_>("session_id")?,"credit_id":row.try_get::<Option<String>,_>("credit_id")?}),
    )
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
            "t" if timestamp.is_none()
                && !value.is_empty()
                && value.bytes().all(|b| b.is_ascii_digit()) =>
            {
                timestamp = Some(
                    value
                        .parse::<i64>()
                        .map_err(|_| ApiError::new(400, "invalid_stripe_signature"))?,
                );
            }
            "t" => return Err(ApiError::new(400, "invalid_stripe_signature")),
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
    signatures
        .iter()
        .any(|signature| {
            hex_decode(signature).is_some_and(|bytes| hmac::verify(&key, &signed, &bytes).is_ok())
        })
        .then_some(())
        .ok_or_else(|| ApiError::new(400, "invalid_stripe_signature"))
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn matches_checkout(stripe: &Stripe, session: &Value) -> bool {
    let live = stripe.secret.starts_with("sk_live_");
    let prefix = if live { "cs_live_" } else { "cs_test_" };
    session["object"] == "checkout.session"
        && session["mode"] == "payment"
        && session["livemode"].as_bool() == Some(live)
        && session["id"]
            .as_str()
            .is_some_and(|id| id.starts_with(prefix))
}

pub(crate) async fn webhook(state: &State, headers: &HeaderMap, body: &[u8]) -> ApiResult {
    let result = process_event(state, headers, body).await;
    if let Err(err) = &result {
        let reason = match err.kind {
            "invalid_stripe_signature" => "signature",
            "payment_scope_mismatch" => "merchant_or_environment",
            "payment_mismatch" | "unknown_payment" | "event_conflict" => "payment",
            _ if err.status >= 500 => "processing",
            _ => "malformed",
        };
        let alert = sqlx::query(
            "INSERT INTO console_stripe_alerts(minute,reason)
             VALUES (console_now_ms()/60000,$1) ON CONFLICT DO NOTHING",
        )
        .bind(reason)
        .execute(&state.db)
        .await;
        if !matches!(alert, Ok(ref row) if row.rows_affected() == 0) {
            eprintln!("stripe_webhook_rejected reason={reason}");
        }
    }
    result
}

async fn process_event(state: &State, headers: &HeaderMap, body: &[u8]) -> ApiResult {
    let stripe = state.stripe.as_ref().ok_or_else(unconfigured)?;
    verify_signature(
        &stripe.webhook_secret,
        crate::entry::single(headers, "stripe-signature")?.ok_or_else(invalid)?,
        body,
        now_secs(),
    )?;
    let event: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let event_id = event["id"]
        .as_str()
        .filter(|id| id.starts_with("evt_") && id.len() <= 96)
        .ok_or_else(invalid)?;
    let kind = event["type"].as_str().unwrap_or("");
    if !matches!(
        kind,
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
    ) {
        return Ok(json!({"received":true}));
    }
    let session = &event["data"]["object"];
    if !event["account"].is_null()
        || !event["context"].is_null()
        || event["livemode"].as_bool() != Some(stripe.secret.starts_with("sk_live_"))
        || !matches_checkout(stripe, session)
        || session["status"] != "complete"
    {
        return Err(ApiError::new(409, "payment_scope_mismatch"));
    }
    if session["payment_status"] == "unpaid" && kind == "checkout.session.completed" {
        return Ok(json!({"received":true,"pending":true}));
    }
    if session["payment_status"] != "paid" {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    apply_paid_session(state, event_id, session).await
}

async fn apply_paid_session(state: &State, event_id: &str, session: &Value) -> ApiResult {
    let session_id = session["id"].as_str().ok_or_else(invalid)?;
    let credit = credit_id(session_id)?;
    let account = session["metadata"]["account"]
        .as_str()
        .ok_or_else(invalid)?;
    let payment_id = session["metadata"]["payment_id"]
        .as_str()
        .ok_or_else(invalid)?;
    let nanos = session["metadata"]["amount_nanos"]
        .as_str()
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or_else(invalid)?;
    let cents = session["amount_total"].as_i64().ok_or_else(invalid)?;
    if session["client_reference_id"] != account
        || session["currency"].as_str() != Some("usd")
        || cents.checked_mul(NANOS_PER_CENT) != Some(nanos)
    {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    wallet_open(&state.db, account).await?;
    let mut tx = state.db.begin().await?;
    let row = sqlx::query(
        "SELECT account,amount_nanos,amount_cents,session_id,status FROM console_stripe_payments WHERE id=$1 FOR UPDATE",
    )
    .bind(payment_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::new(404, "unknown_payment"))?;
    if row.try_get::<String, _>("account")? != account
        || row.try_get::<i64, _>("amount_nanos")? != nanos
        || row.try_get::<i64, _>("amount_cents")? != cents
        || row.try_get::<Option<String>, _>("session_id")?.as_deref() != Some(session_id)
    {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    let inserted = sqlx::query("INSERT INTO console_stripe_events(event_id,payment_id) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(event_id).bind(payment_id).execute(&mut *tx).await?;
    if inserted.rows_affected() == 0 {
        let same: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM console_stripe_events WHERE event_id=$1 AND payment_id=$2)",
        )
        .bind(event_id)
        .bind(payment_id)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            return Err(ApiError::new(409, "event_conflict"));
        }
        return Ok(json!({"received":true,"duplicate":true}));
    }
    let status = row.try_get::<String, _>("status")?;
    if status == "credited" {
        tx.commit().await?;
        return Ok(json!({"received":true,"outcome":"already_applied","credit_id":credit}));
    }
    if status != "open" {
        return Err(ApiError::new(409, "payment_mismatch"));
    }
    let receipt = state.credit_relay(json!({"account":account,"credit_id":credit,"amount":{"currency":"USD","minor_units":nanos}})).await?;
    if !matches!(
        receipt["outcome"].as_str(),
        Some("applied" | "already_applied")
    ) {
        return Err(ApiError::new(502, "invalid_credit_receipt"));
    }
    sqlx::query("UPDATE console_stripe_payments SET status='credited',credit_id=$2,credited_at=console_now_ms() WHERE id=$1 AND status<>'credited'")
        .bind(payment_id).bind(&credit).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"received":true,"outcome":receipt["outcome"],"credit_id":credit}))
}

#[cfg(test)]
pub(crate) fn sign_for_test(secret: &[u8], payload: &[u8], timestamp: i64) -> String {
    let mut signed = timestamp.to_string().into_bytes();
    signed.push(b'.');
    signed.extend_from_slice(payload);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let tag = hmac::sign(&key, &signed);
    let mut hex = String::new();
    for b in tag.as_ref() {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    format!("t={timestamp},v1={hex}")
}

#[cfg(test)]
impl Stripe {
    pub(crate) fn test(secret: &str, webhook: &str) -> Self {
        Self {
            secret: secret.into(),
            webhook_secret: webhook.as_bytes().to_vec().into(),
            api_host: "api.stripe.com".into(),
            mock: true,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_database;
    use axum::http::HeaderValue;
    use std::{net::Ipv4Addr, sync::Arc};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::Mutex,
    };

    pub(crate) fn signed(body: &[u8]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "stripe-signature",
            HeaderValue::from_str(&sign_for_test(b"whsec_test_secret_value", body, now_secs()))
                .unwrap(),
        );
        headers
    }

    #[test]
    fn converts_whole_cents_to_usd_nanos() {
        assert_eq!(parse_amount("1.00").unwrap(), (100, 1_000_000_000));
        assert_eq!(parse_amount("10.50").unwrap(), (1050, 10_500_000_000));
        for bad in ["0.49", "0.50", "0.99", "0.501", "00.50", "10.", "1.234", ""] {
            assert!(parse_amount(bad).is_err(), "{bad}");
        }
        assert_eq!(amount_text(10_500_000_000), "10.50");
    }

    #[test]
    fn checkout_returns_to_the_console() {
        let form = checkout_form(
            "https://example.org",
            "u_customer",
            "pay_123",
            1050,
            10_500_000_000,
        );
        assert!(form.contains(
            "success_url=https%3A%2F%2Fexample.org%2Fconsole%2F%3Fpaid%3D1%26id%3Dpay_123"
        ));
        assert!(form.contains("cancel_url=https%3A%2F%2Fexample.org%2Fconsole%2F%3Fpaid%3D0"));
        assert!(form.contains("unit_amount%5D=1050"));
    }

    #[test]
    fn verifies_stripe_signatures_and_rejects_tampering() {
        let secret = b"whsec_test_secret_value";
        let payload = br#"{"id":"evt_1"}"#;
        let now = 1_700_000_000;
        let header = sign_for_test(secret, payload, now);
        assert_eq!(verify_signature(secret, &header, payload, now), Ok(()));
        assert!(verify_signature(secret, &header, br#"{"id":"evt_2"}"#, now).is_err());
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
            u128::from_be_bytes(crate::session::random::<16>().unwrap())
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE SCHEMA {schema}; SET search_path TO {schema};
             CREATE FUNCTION console_now_ms() RETURNS bigint LANGUAGE sql STABLE AS $$ SELECT floor(extract(epoch FROM statement_timestamp())*1000)::bigint $$;
             CREATE TABLE balances(account text, currency text, available bigint, held bigint, deposited bigint);"
        ))).execute(&pool).await.unwrap();
        migrate(&pool).await.unwrap();
        (pool, database)
    }

    pub(crate) async fn mock_relay() -> (u16, Arc<Mutex<Vec<Value>>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]);
                let value: Value =
                    serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap_or(""))
                        .unwrap_or(json!({}));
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
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}", payload.len());
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (port, seen)
    }

    pub(crate) fn paid_event(id: &str, payment_id: &str, session_id: &str) -> Vec<u8> {
        json!({"id":id,"livemode":false,"type":"checkout.session.completed","data":{"object":{
            "object":"checkout.session","mode":"payment","livemode":false,"status":"complete","id":session_id,"payment_status":"paid","currency":"usd","amount_total":1050,"client_reference_id":"u_customer","metadata":{"account":"u_customer","payment_id":payment_id,"amount_nanos":"10500000000"}}}}).to_string().into_bytes()
    }

    async fn check_rejections(state: &State, body: &[u8]) {
        let original: Value = serde_json::from_slice(body).unwrap();
        let mut forged = body.to_vec();
        forged.push(b' ');
        assert!(webhook(state, &signed(body), &forged).await.is_err());
        for (key, value) in [
            ("account", json!("acct_different")),
            ("context", json!("acct_connected")),
            ("livemode", json!(true)),
        ] {
            let mut event = original.clone();
            event[key] = value;
            let bad = serde_json::to_vec(&event).unwrap();
            assert_eq!(
                webhook(state, &signed(&bad), &bad).await.unwrap_err().kind,
                "payment_scope_mismatch"
            );
        }
        for (key, value) in [
            ("livemode", json!(true)),
            ("mode", json!("subscription")),
            ("status", json!("expired")),
            ("payment_status", json!("no_payment_required")),
            ("id", json!("cs_live_other")),
        ] {
            let mut event = original.clone();
            event["data"]["object"][key] = value;
            let bad = serde_json::to_vec(&event).unwrap();
            assert!(webhook(state, &signed(&bad), &bad).await.is_err());
        }
        let reasons: i64 =
            sqlx::query_scalar("SELECT count(DISTINCT reason) FROM console_stripe_alerts")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(reasons, 3);
        let events: i64 = sqlx::query_scalar("SELECT count(*) FROM console_stripe_events")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(events, 0);
    }

    async fn pending_event(state: &State, body: &[u8]) {
        let mut event: Value = serde_json::from_slice(body).unwrap();
        event["id"] = json!("evt_delayed");
        event["data"]["object"]["payment_status"] = json!("unpaid");
        let data = serde_json::to_vec(&event).unwrap();
        assert_eq!(
            webhook(state, &signed(&data), &data).await.unwrap()["pending"],
            true
        );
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
        let payment_id = created["payment_id"].as_str().unwrap().to_owned();
        let session_id = created["session_id"].as_str().unwrap().to_owned();
        assert!(created["checkout_url"]
            .as_str()
            .unwrap()
            .starts_with("https://checkout.stripe.com/"));
        assert!(status(&state, "u_other", &format!("id={payment_id}"))
            .await
            .is_err());
        let body = paid_event(&format!("evt_{payment_id}"), &payment_id, &session_id);
        check_rejections(&state, &body).await;
        pending_event(&state, &body).await;
        assert!(seen.lock().await.is_empty());
        let mut wrong: Value = serde_json::from_slice(&body).unwrap();
        for (key, value) in [
            ("currency", json!("eur")),
            ("amount_total", json!(1)),
            ("client_reference_id", json!("u_other")),
        ] {
            let field = &mut wrong["data"]["object"][key];
            let original = field.take();
            *field = value;
            let bad = serde_json::to_vec(&wrong).unwrap();
            assert!(webhook(&state, &signed(&bad), &bad).await.is_err());
            wrong["data"]["object"][key] = original;
        }
        state.port = 0;
        assert!(webhook(&state, &signed(&body), &body).await.is_err());
        state.port = port;
        assert_eq!(
            webhook(&state, &signed(&body), &body).await.unwrap()["outcome"],
            "applied"
        );
        assert_eq!(
            webhook(&state, &signed(&body), &body).await.unwrap()["duplicate"],
            true
        );
        let replay = paid_event("evt_second_delivery", &payment_id, &session_id);
        assert_eq!(
            webhook(&state, &signed(&replay), &replay).await.unwrap()["outcome"],
            "already_applied"
        );
        pending_event(&state, &body).await;
        let mut event: Value = serde_json::from_slice(&body).unwrap();
        event["type"] = json!("checkout.session.async_payment_succeeded");
        event["id"] = json!("evt_async");
        let data = serde_json::to_vec(&event).unwrap();
        assert_eq!(
            webhook(&state, &signed(&data), &data).await.unwrap()["outcome"],
            "already_applied"
        );
        let second = create(&state, "u_customer", br#"{"amount":"10.50"}"#)
            .await
            .unwrap();
        let reused = paid_event(
            "evt_second_delivery",
            second["payment_id"].as_str().unwrap(),
            second["session_id"].as_str().unwrap(),
        );
        assert_eq!(
            webhook(&state, &signed(&reused), &reused)
                .await
                .unwrap_err()
                .kind,
            "event_conflict"
        );
        let credits = seen.lock().await;
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0]["credit_id"], format!("stripe-{session_id}"));
        assert_eq!(
            status(&state, "u_customer", &format!("id={payment_id}"))
                .await
                .unwrap()["status"],
            "credited"
        );
    }
}
