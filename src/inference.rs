//! Fixed OpenAI-compatible customer routes. The admin client is never used for inference.
use crate::{ApiError, ApiResult, State};
use axum::{
    body::{to_bytes, Body, Bytes},
    http::{HeaderValue, Method, Request},
    response::Response,
};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{net::Ipv4Addr, time::Duration};
use tokio::{net::TcpStream, time::timeout};

fn unavailable() -> ApiError {
    ApiError::new(502, "relay_unavailable")
}
fn denied() -> ApiError {
    ApiError::new(401, "unauthenticated")
}

fn key_id(key: &str) -> Option<&str> {
    let (id, material) = key.split_once('.')?;
    let valid = |v: &str| {
        v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    (id.len() == 32 && material.len() == 64 && valid(id) && valid(material)).then_some(id)
}

#[derive(Clone, Copy)]
pub(super) enum Endpoint {
    Models,
    Chat,
}
impl Endpoint {
    pub(super) fn route(method: &Method, path: &str) -> Option<Self> {
        match (method.as_str(), path) {
            ("GET", "/v1/models") => Some(Self::Models),
            ("POST", "/v1/chat/completions") => Some(Self::Chat),
            _ => None,
        }
    }
}

async fn forward(
    port: u16,
    endpoint: Endpoint,
    key: &str,
    body: Bytes,
) -> Result<Response, ApiError> {
    key_id(key).ok_or_else(denied)?;
    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|_| unavailable())?;
    let (mut client, connection) = http1::handshake(TokioIo::new(socket))
        .await
        .map_err(|_| unavailable())?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let mut token = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| denied())?;
    token.set_sensitive(true);
    let request = match endpoint {
        Endpoint::Models => Request::get("/v1/models"),
        Endpoint::Chat => Request::post("/v1/chat/completions"),
    }
    .header("host", format!("127.0.0.1:{port}"))
    .header("authorization", token)
    .header("connection", "close")
    .header("content-type", "application/json")
    .body(http_body_util::Full::new(body))
    .map_err(|_| unavailable())?;
    let reply = client
        .send_request(request)
        .await
        .map_err(|_| unavailable())?;
    let (parts, body) = reply.into_parts();
    let mut response = Response::new(Body::new(body));
    *response.status_mut() = parts.status;
    let event_stream = parts
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.split(';').next() == Some("text/event-stream"));
    let kind = if event_stream {
        "text/event-stream"
    } else {
        "application/json"
    };
    response
        .headers_mut()
        .insert("content-type", HeaderValue::from_static(kind));
    for name in ["x-request-id", "retry-after", "www-authenticate"] {
        if let Some(value) = parts.headers.get(name) {
            response.headers_mut().insert(name, value.clone());
        }
    }
    Ok(response)
}

pub(super) async fn api(
    state: &State,
    endpoint: Endpoint,
    authorization: Option<&str>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let key = authorization
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(denied)?;
    if state.ops || (matches!(endpoint, Endpoint::Models) && !body.is_empty()) {
        return Err(ApiError::new(400, "invalid_request"));
    }
    forward(state.port, endpoint, key, body).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chat {
    key: String,
    model: String,
    prompt: String,
    max_tokens: u32,
}
impl Chat {
    fn payload(&self) -> Result<Bytes, ApiError> {
        let invalid = || ApiError::new(422, "invalid_request");
        if self.prompt.trim().is_empty()
            || self.prompt.len() > 8192
            || self.model.is_empty()
            || self.model.len() > 256
            || self
                .model
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
            || !(1..=4096).contains(&self.max_tokens)
        {
            return Err(invalid());
        }
        serde_json::to_vec(
            &json!({"model":self.model,"messages":[{"role":"user","content":self.prompt}],
          "stream":false,"max_tokens":self.max_tokens}),
        )
        .map(Bytes::from)
        .map_err(|_| invalid())
    }
}
pub(super) async fn play(state: &State, account: &str, body: &[u8]) -> ApiResult {
    let request =
        serde_json::from_slice::<Chat>(body).map_err(|_| ApiError::new(422, "invalid_request"))?;
    let payload = request.payload()?;
    let id = key_id(&request.key).ok_or_else(denied)?;
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM api_keys WHERE account=$1 AND key_id=$2 AND status='active')",
    )
    .bind(account)
    .bind(id)
    .fetch_one(&state.identity)
    .await?;
    if !owned {
        return Err(denied());
    }
    timeout(Duration::from_secs(85),async {
        let reply=forward(state.port,Endpoint::Chat,&request.key,payload).await?;
        if !reply.status().is_success(){
            return Err(match reply.status().as_u16(){
                401|403=>denied(),
                402=>ApiError::new(402,"insufficient_balance"),
                404=>ApiError::new(404,"model_not_found"),
                429=>ApiError::new(429,"rate_limited"),
                400|422=>ApiError::new(422,"invalid_request"),
                409=>ApiError::new(409,"duplicate_request"),
                _=>unavailable()
            });
        }
        let bytes=to_bytes(reply.into_body(),1024*1024).await.map_err(|_|unavailable())?;
        let data:Value=serde_json::from_slice(&bytes).map_err(|_|unavailable())?;
        let answer=data["choices"][0]["message"]["content"].as_str().ok_or_else(unavailable)?;
        let usage=&data["usage"];
        Ok(json!({"answer":answer,"model":request.model,"input":usage["prompt_tokens"].as_u64(),"output":usage["completion_tokens"].as_u64()}))
    }).await.map_err(|_|ApiError::new(504,"relay_timeout"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_customer_methods_and_valid_credentials() {
        assert!(Endpoint::route(&Method::GET, "/v1/models").is_some());
        assert!(Endpoint::route(&Method::GET, "/v1/chat/completions").is_none());
        assert!(Endpoint::route(&Method::POST, "/admin/v1/keys").is_none());
        let sample = format!("{}.{}", "a".repeat(32), "b".repeat(64));
        assert_eq!(key_id(&sample), Some(&sample[..32]));
        assert!(key_id("").is_none());
        assert!(key_id(&format!("{sample} ")).is_none());
    }
    #[test]
    fn only_chat_data_reaches_the_relay_body() {
        let mut msg = Chat {
            key: "not-for-upstream".into(),
            model: "model".into(),
            prompt: "text".into(),
            max_tokens: 12,
        };
        let json: Value = serde_json::from_slice(&msg.payload().unwrap()).unwrap();
        assert_eq!(json["messages"][0]["content"], "text");
        assert!(json.get("key").is_none());
        assert!(serde_json::from_value::<Chat>(
            json!({"key":"k","model":"m","prompt":"p","max_tokens":12,"account":"x"})
        )
        .is_err());
        msg.max_tokens = 0;
        assert!(msg.payload().is_err());
        msg.max_tokens = 4097;
        assert!(msg.payload().is_err());
    }
}
