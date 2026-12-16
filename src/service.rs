//! Integration tests for the service modules before starting the HTTPS listeners.
//! These modules share one test state and the same database fixtures.
#![forbid(unsafe_code)]
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::Mutex;

pub mod access;
mod assets;
pub mod bridge;
pub mod identity_v2;
pub mod session;

#[derive(Debug, PartialEq, Eq)]
pub struct ApiError {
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
pub struct Actor {
    account: String,
    username: String,
    role: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Funding {
    Approval,
    TestReceipts,
    LegacyDirect,
}

pub struct State {
    pub identity_v2: bool,
    pub funding: Funding,
    pub assets: assets::Assets,
    pub db: PgPool,
    pub identity: PgPool,
    pub ops: bool,
    pub origin: String,
    pub port: u16,
    pub bearer: Arc<str>,
    pub mutation: Arc<Mutex<()>>,
}
