//! Local dual-origin HTTPS server. Reads one private configuration object from stdin.
#![forbid(unsafe_code)]
use std::{convert::Infallible, io, net::Ipv4Addr, path::PathBuf, sync::Arc, time::Duration};

use axum::{body::Body, response::Response};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::{
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    ServerConfig,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::{
    net::TcpListener,
    sync::{Mutex, Semaphore},
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

mod access;
mod assets;
mod bridge;
mod customer;
mod entry;
mod identity_v2;
mod ops;
mod session;
#[cfg(test)]
mod test_database;

#[derive(Debug, PartialEq, Eq)]
struct ApiError {
    status: u16,
    kind: &'static str,
}
impl ApiError {
    const fn new(status: u16, kind: &'static str) -> Self {
        Self { status, kind }
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(_: sqlx::Error) -> Self {
        Self::new(503, "database_unavailable")
    }
}
type ApiResult = Result<Value, ApiError>;

#[derive(Debug, PartialEq, Eq)]
struct Actor {
    account: String,
    username: String,
    role: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Funding {
    Approval,
    TestReceipts,
    LegacyDirect,
}

struct State {
    identity_v2: bool,
    funding: Funding,
    assets: assets::Assets,
    db: PgPool,
    identity: PgPool,
    ops: bool,
    origin: String,
    port: u16,
    bearer: Arc<str>,
    mutation: Arc<Mutex<()>>,
}

#[cfg(test)]
fn test_state(db: PgPool, ops: bool) -> State {
    State {
        identity_v2: false,
        funding: Funding::Approval,
        assets: assets::Assets::default(),
        identity: db.clone(),
        db,
        ops,
        origin: "https://localhost:9000".into(),
        port: 0,
        bearer: "".into(),
        mutation: Arc::default(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    identity_v2: bool,
    #[serde(default)]
    direct_funding_for_tests: bool,
    #[serde(default)]
    allow_test_payment_credits: bool,
    #[serde(default)]
    operators: Vec<access::Operator>,
    web_dist: Option<PathBuf>,
    certificate: PathBuf,
    private_key: PathBuf,
    database: String,
    identity: String,
    admin_token: String,
    ops_password: String,
    relay_port: u16,
}

fn tls(config: &Config) -> io::Result<TlsAcceptor> {
    let cert = CertificateDer::from(std::fs::read(&config.certificate)?);
    let key = PrivatePkcs8KeyDer::from(std::fs::read(&config.private_key)?);
    let tls = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key.into())
        .map_err(io::Error::other)?;
    Ok(TlsAcceptor::from(Arc::new(tls)))
}

async fn serve(listener: TcpListener, tls: TlsAcceptor, state: Arc<State>) -> io::Result<()> {
    let slots = Arc::new(Semaphore::new(64));
    loop {
        let permit = slots
            .clone()
            .acquire_owned()
            .await
            .map_err(io::Error::other)?;
        let (socket, _) = listener.accept().await?;
        let tls = tls.clone();
        let state = state.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(Ok(stream)) = timeout(Duration::from_secs(5), tls.accept(socket)).await else {
                return;
            };
            let service = service_fn(move |request| {
                let state = state.clone();
                async move { Ok::<Response<Body>, Infallible>(entry::handle(&state, request).await) }
            });
            let mut builder = http1::Builder::new();
            builder
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(5))
                .max_buf_size(32 * 1024)
                .max_headers(64)
                .keep_alive(false);
            let _ = timeout(
                Duration::from_secs(30),
                builder.serve_connection(TokioIo::new(stream), service),
            )
            .await;
        });
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config: Config = serde_json::from_reader(io::stdin().lock())?;
    if config
        .operators
        .iter()
        .any(|op| op.password == config.ops_password)
    {
        return Err(io::Error::other("duplicate operator credentials").into());
    }
    let funding = match (
        config.direct_funding_for_tests,
        config.allow_test_payment_credits,
    ) {
        (false, false) => Funding::Approval,
        (false, true) => Funding::TestReceipts,
        (true, false) => Funding::LegacyDirect,
        (true, true) => return Err(io::Error::other("incompatible test funding modes").into()),
    };
    let tls = tls(&config)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let internal = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let db = PgPoolOptions::new()
        .max_connections(12)
        .acquire_timeout(Duration::from_secs(4))
        .connect(&config.database)
        .await?;
    let identity = PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(4))
        .connect(&config.identity)
        .await?;
    let customer = State {
        identity_v2: config.identity_v2,
        funding: Funding::Approval,
        assets: assets::Assets::load(config.web_dist.as_deref())?,
        db,
        identity,
        ops: false,
        origin: format!("https://127.0.0.1:{}", listener.local_addr()?.port()),
        port: config.relay_port,
        bearer: config.admin_token.into(),
        mutation: Arc::default(),
    };
    session::migrate(&customer, &config.ops_password)
        .await
        .map_err(|_| io::Error::other("account schema"))?;
    session::verify_owner(&customer.db, config.ops_password)
        .await
        .map_err(|_| io::Error::other("owner credential mismatch"))?;
    ops::approval::migrate(&customer.db)
        .await
        .map_err(|_| io::Error::other("approval schema"))?;
    if config.direct_funding_for_tests && (!config.operators.is_empty() || sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS(SELECT 1 FROM console_accounts WHERE role='admin' AND account<>'ops_admin')
         OR EXISTS(SELECT 1 FROM console_approvals)"
    ).fetch_one(&customer.db).await?) {
        return Err(io::Error::other("legacy tests require an isolated operator database").into());
    }
    access::bootstrap(&customer, &config.operators)
        .await
        .map_err(|_| io::Error::other("operator configuration"))?;
    drop(config.operators);
    bridge::migrate(&customer.db).await?;
    if customer.identity_v2 {
        identity_v2::migrate(&customer.identity).await?;
    }
    let ops = State {
        identity_v2: false,
        funding,
        assets: customer.assets.clone(),
        db: customer.db.clone(),
        identity: customer.identity.clone(),
        ops: true,
        origin: format!("https://localhost:{}", internal.local_addr()?.port()),
        port: customer.port,
        bearer: customer.bearer.clone(),
        mutation: customer.mutation.clone(),
    };
    let ops = Arc::new(ops);
    ops::start_monitor(&ops)
        .await
        .map_err(|_| io::Error::other("health history"))?;
    println!("{}", json!({"customer":customer.origin,"ops":ops.origin}));
    tokio::select! {
        result=serve(listener,tls.clone(),Arc::new(customer))=>result?,
        result=serve(internal,tls,ops)=>result?,
        result=tokio::signal::ctrl_c()=>result?,
    }
    Ok(())
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    if run().await.is_err() {
        eprintln!("Console startup or listener failed. Check local TLS files, database and relay configuration.");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
