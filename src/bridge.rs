//! A server-owned local relay connection. Browser requests never choose an upstream URL.
use crate::{ApiError, ApiResult, State};
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use http_body_util::Full;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use sqlx::PgPool;
use std::{net::Ipv4Addr, time::Duration};
use tokio::{net::TcpStream, time::timeout};

const SCHEMA:&str = "
CREATE TABLE IF NOT EXISTS console_audit(
    id BIGSERIAL PRIMARY KEY, at BIGINT NOT NULL DEFAULT console_now_ms(),
    account TEXT NOT NULL, role TEXT NOT NULL, action TEXT NOT NULL, target TEXT NOT NULL, status INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS router_disabled_accounts(account TEXT PRIMARY KEY);
CREATE OR REPLACE FUNCTION console_access_sync() RETURNS trigger LANGUAGE plpgsql
SET search_path FROM CURRENT AS $$
BEGIN
    IF NEW.enabled THEN
        DELETE FROM router_disabled_accounts WHERE account=NEW.account;
    ELSE
        INSERT INTO router_disabled_accounts(account) VALUES(NEW.account) ON CONFLICT DO NOTHING;
    END IF;
    RETURN NEW;
END $$;
CREATE OR REPLACE TRIGGER console_access_change AFTER INSERT OR UPDATE OF enabled ON console_accounts
FOR EACH ROW WHEN (NEW.role='customer') EXECUTE FUNCTION console_access_sync();
INSERT INTO router_disabled_accounts(account)
SELECT account FROM console_accounts WHERE role='customer' AND NOT enabled ON CONFLICT DO NOTHING;
";
pub(crate) async fn migrate(db: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
    tx.commit().await
}

fn allowed(ops: bool, route: &str) -> bool {
    if ops {
        matches!(
            route,
            "keys/limits"
                | "keys/disable"
                | "keys/revoke"
                | "credits"
                | "holds"
                | "holds/settle"
                | "holds/release"
                | "price-reviews"
                | "price-reviews/confirm"
                | "price-reviews/reject"
        )
    } else {
        matches!(
            route,
            "accounts"
                | "keys"
                | "keys/disable"
                | "keys/revoke"
                | "accounts/customer-type"
                | "accounts/customer-type/lookup"
        )
    }
}
fn upstream() -> ApiError {
    ApiError::new(502, "relay_unavailable")
}

impl State {
    pub(crate) async fn relay_alive(&self) -> bool {
        let probe = async {
            let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
                .await
                .ok()?;
            let (mut client, connection) = http1::handshake(TokioIo::new(socket)).await.ok()?;
            let req = Request::get("/healthz")
                .header("host", format!("127.0.0.1:{}", self.port))
                .header("connection", "close")
                .body(Body::empty())
                .ok()?;
            let reply = async move {
                let response = client.send_request(req).await.ok()?;
                if response.status() != 200 {
                    return None;
                }
                let bytes = to_bytes(Body::new(response.into_body()), 16).await.ok()?;
                (bytes.as_ref() == b"ok").then_some(())
            };

            let (_, ok) = tokio::join!(connection, reply);
            ok
        };
        matches!(timeout(Duration::from_secs(3), probe).await, Ok(Some(())))
    }

    pub(crate) async fn admin(&self, route: &str, body: Value) -> ApiResult {
        if !allowed(self.ops, route) {
            return Err(ApiError::new(403, "forbidden"));
        }
        timeout(Duration::from_secs(8), self.send(route, body))
            .await
            .map_err(|_| ApiError::new(504, "relay_timeout"))?
    }
    /// Verified Stripe payments credit through Router without exposing the admin route to browsers.
    pub(crate) async fn credit_relay(&self, body: Value) -> ApiResult {
        timeout(Duration::from_secs(8), self.send("credits", body))
            .await
            .map_err(|_| ApiError::new(504, "relay_timeout"))?
    }
    async fn send(&self, route: &str, body: Value) -> ApiResult {
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
            .await
            .map_err(|_| upstream())?;
        let (mut client, connection) = http1::handshake(TokioIo::new(socket))
            .await
            .map_err(|_| upstream())?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let content = serde_json::to_vec(&body).map_err(|_| upstream())?;
        let req = Request::post(format!("/admin/v1/{route}"))
            .header("host", format!("127.0.0.1:{}", self.port))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {}", self.bearer))
            .header("connection", "close")
            .body(Full::new(axum::body::Bytes::from(content)))
            .map_err(|_| upstream())?;
        let result = client.send_request(req).await.map_err(|_| upstream())?;
        let status = result.status();
        let bytes = to_bytes(Body::new(result.into_body()), 2 * 1024 * 1024)
            .await
            .map_err(|_| upstream())?;
        if !status.is_success() {
            if status.as_u16() == 422
                && route == "holds/settle"
                && serde_json::from_slice::<Value>(&bytes)
                    .is_ok_and(|v| v["code"] == "overdraft_limit_exceeded")
            {
                return Err(ApiError::new(422, "overdraft_limit_exceeded"));
            }
            let failure = match status.as_u16() {
                400 | 422 => ApiError::new(422, "invalid_input"),
                404 => ApiError::new(404, "not_found"),
                409 => ApiError::new(409, "conflict"),
                429 => ApiError::new(429, "rate_limited"),
                _ => upstream(),
            };
            return Err(failure);
        }
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|_| upstream())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn privilege_boundary() {
        for route in [
            "credits",
            "price-reviews/confirm",
            "keys/limits",
            "holds/settle",
        ] {
            assert!(allowed(true, route));
            assert!(!allowed(false, route));
        }
        for route in [
            "/credits",
            "keys/../credits",
            "keys?x=1",
            "http://example.org/",
        ] {
            for ops in [true, false] {
                assert!(!allowed(ops, route));
            }
        }
    }
}
