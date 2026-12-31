//! Fixed OpenAI-compatible customer routes. The admin client is never used for inference.
pub(crate) mod requests;
use crate::{ApiError, ApiResult, State};
use axum::{
    body::{to_bytes, Body, Bytes},
    http::{HeaderValue, Method, Request},
    response::Response,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
pub(crate) use requests::SCHEMA;
use ring::digest::{digest, Context, SHA256};
use serde::Deserialize;
use serde_json::json;
use std::{net::Ipv4Addr, time::Duration};
use subtle::ConstantTimeEq;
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

async fn active_account(state: &State, key: &str) -> Result<String, ApiError> {
    let id = key_id(key).ok_or_else(denied)?;
    let (account, expected): (String, Vec<u8>) = sqlx::query_as(
        "SELECT account,decode(hash,'hex') FROM api_keys WHERE key_id=$1 AND status='active'",
    )
    .bind(id)
    .fetch_optional(&state.identity)
    .await?
    .ok_or_else(denied)?;
    if !bool::from(digest(&SHA256, key.as_bytes()).as_ref().ct_eq(&expected)) {
        return Err(denied());
    }
    let suspended: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM router_disabled_accounts WHERE account=$1)",
    )
    .bind(&account)
    .fetch_one(&state.db)
    .await?;
    if suspended {
        return Err(denied());
    }
    Ok(account)
}

fn request_id(account: &str, external: Option<&str>) -> Result<String, ApiError> {
    let Some(value) = external else {
        return Ok(format!(
            "bc_{}",
            URL_SAFE_NO_PAD.encode(crate::session::random::<24>()?)
        ));
    };
    if !(1..=255).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ApiError::new(400, "invalid_idempotency_key"));
    }
    let mut hash = Context::new(&SHA256);
    hash.update(b"burncloud/v1/chat/completions\0");
    hash.update(account.as_bytes());
    hash.update(b"\0");
    hash.update(value.as_bytes());
    Ok(format!("bc_{}", URL_SAFE_NO_PAD.encode(hash.finish())))
}

#[derive(Clone, Copy)]
pub(super) enum Endpoint<'a> {
    Models,
    Chat,
    Status(&'a str),
}
impl<'a> Endpoint<'a> {
    pub(super) fn route(method: &Method, path: &'a str) -> Option<Self> {
        match (method.as_str(), path) {
            ("GET", "/v1/models") => Some(Self::Models),
            ("POST", "/v1/chat/completions") => Some(Self::Chat),
            ("GET", other) => other
                .strip_prefix("/v1/requests/")
                .filter(|id| requests::valid(id))
                .map(Self::Status),
            _ => None,
        }
    }
}

async fn forward(
    port: u16,
    endpoint: Endpoint<'_>,
    key: &str,
    request_id: Option<&str>,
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
        Endpoint::Chat => Request::post("/v1/chat/completions")
            .header("idempotency-key", request_id.ok_or_else(unavailable)?),
        Endpoint::Status(_) => return Err(unavailable()),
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
    if let Some(id) = request_id {
        response.headers_mut().insert(
            "x-request-id",
            HeaderValue::from_str(id).map_err(|_| unavailable())?,
        );
    }
    for name in ["retry-after", "www-authenticate"] {
        if let Some(value) = parts.headers.get(name) {
            response.headers_mut().insert(name, value.clone());
        }
    }
    Ok(response)
}

pub(super) async fn api(
    state: &State,
    endpoint: Endpoint<'_>,
    authorization: Option<&str>,
    idempotency: Option<&str>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let key = authorization
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(denied)?;
    if state.ops || (!matches!(endpoint, Endpoint::Chat) && !body.is_empty()) {
        return Err(ApiError::new(400, "invalid_request"));
    }
    let account = active_account(state, key).await?;
    match endpoint {
        Endpoint::Status(id) => requests::status(&state.db, &account, id).await,
        Endpoint::Models => forward(state.port, endpoint, key, None, body).await,
        Endpoint::Chat => {
            let id = request_id(&account, idempotency)?;
            crate::ops::admission::admit(&state.db).await?;
            if idempotency.is_some() {
                if let Some(replay) = requests::claim(&state.db, &account, &id, &body).await? {
                    return Ok(replay);
                }
            }
            match forward(state.port, endpoint, key, Some(&id), body).await {
                Ok(reply) if idempotency.is_some() => {
                    requests::received(&state.db, &account, &id, reply).await
                }
                Err(err) if idempotency.is_some() => {
                    requests::uncertain(&state.db, &account, &id, err.status).await
                }
                result => result,
            }
        }
    }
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
    fn receipt(&self, id: &str, bytes: &[u8]) -> ApiResult {
        #[derive(Deserialize)]
        struct Completion {
            object: String,
            error: Option<serde::de::IgnoredAny>,
            model: String,
            choices: [Choice; 1],
            usage: Usage,
        }
        #[derive(Deserialize)]
        struct Choice {
            index: u32,
            message: Message,
            finish_reason: String,
        }
        #[derive(Deserialize)]
        struct Message {
            role: String,
            content: String,
        }
        #[derive(Deserialize)]
        struct Usage {
            #[serde(rename = "prompt_tokens")]
            input: u64,
            #[serde(rename = "completion_tokens")]
            output: u64,
            #[serde(rename = "total_tokens")]
            total: u64,
            prompt_tokens_details: Option<InputDetails>,
            completion_tokens_details: Option<OutputDetails>,
        }
        #[derive(Deserialize)]
        struct InputDetails {
            #[serde(default)]
            cached_tokens: u64,
        }
        #[derive(Deserialize)]
        struct OutputDetails {
            #[serde(default)]
            reasoning_tokens: u64,
        }
        let reply: Completion = serde_json::from_slice(bytes).map_err(|_| unavailable())?;
        let [choice] = reply.choices;
        let usage = reply.usage;
        if reply.object != "chat.completion"
            || reply.error.is_some()
            || reply.model != self.model
            || choice.index != 0
            || choice.message.role != "assistant"
            || choice.message.content.trim().is_empty()
            || !matches!(choice.finish_reason.as_str(), "stop" | "length")
            || usage.input == 0
            || !(1..=u64::from(self.max_tokens)).contains(&usage.output)
            || usage.input.checked_add(usage.output) != Some(usage.total)
            || usage
                .prompt_tokens_details
                .is_some_and(|v| v.cached_tokens > usage.input)
            || usage
                .completion_tokens_details
                .is_some_and(|v| v.reasoning_tokens > usage.output)
        {
            return Err(unavailable());
        }
        Ok(
            json!({"request_id":id,"answer":choice.message.content,"model":reply.model,
            "input":usage.input,"output":usage.output,"finish_reason":choice.finish_reason}),
        )
    }
}
pub(super) async fn play(state: &State, account: &str, body: &[u8]) -> ApiResult {
    let request =
        serde_json::from_slice::<Chat>(body).map_err(|_| ApiError::new(422, "invalid_request"))?;
    let payload = request.payload()?;
    if state.ops || active_account(state, &request.key).await? != account {
        return Err(denied());
    }
    crate::ops::admission::admit(&state.db).await?;
    let id = request_id(account, None)?;
    timeout(Duration::from_secs(85), async {
        let reply = forward(state.port, Endpoint::Chat, &request.key, Some(&id), payload).await?;
        if !reply.status().is_success() {
            return Err(match reply.status().as_u16() {
                401 | 403 => denied(),
                402 => ApiError::new(402, "insufficient_balance"),
                404 => ApiError::new(404, "model_not_found"),
                429 => ApiError::new(429, "rate_limited"),
                400 | 422 => ApiError::new(422, "invalid_request"),
                409 => ApiError::new(409, "duplicate_request"),
                _ => unavailable(),
            });
        }
        let bytes = to_bytes(reply.into_body(), 1024 * 1024)
            .await
            .map_err(|_| unavailable())?;
        request.receipt(&id, &bytes)
    })
    .await
    .map_err(|_| ApiError::new(504, "relay_timeout"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn external_keys_are_scoped_stable_and_never_used_as_request_ids() {
        let id = request_id("a", Some("sensitive+&%")).unwrap();
        for _ in 0..10 {
            assert_eq!(id, request_id("a", Some("sensitive+&%")).unwrap());
        }
        assert!(!id.contains("sensitive"));
        assert_ne!(id, request_id("b", Some("sensitive+&%")).unwrap());
        assert_ne!(id, request_id("a", Some("different")).unwrap());
        assert_ne!(
            request_id("a", None).unwrap(),
            request_id("a", None).unwrap()
        );
        for bad in ["", "a b", "\r", &"x".repeat(256)] {
            assert_eq!(request_id("a", Some(bad)).unwrap_err().status, 400);
        }
    }

    #[test]
    fn trial_rejects_a_wrong_model_empty_answer_or_inconsistent_usage() {
        let chat = Chat {
            key: String::new(),
            model: "m".into(),
            prompt: "p".into(),
            max_tokens: 4,
        };
        let valid = json!({"object":"chat.completion","error":null,"model":"m",
            "choices":[{"index":0,"message":{"role":"assistant","content":"56"},"finish_reason":"length"}],
            "usage":{"prompt_tokens":2,"completion_tokens":4,"total_tokens":6}});
        let receipt = chat
            .receipt("bc_test", &serde_json::to_vec(&valid).unwrap())
            .unwrap();
        assert_eq!(receipt["request_id"], "bc_test");
        assert_eq!(receipt["finish_reason"], "length");
        for (path, bad) in [
            ("/error", json!({"message":"failure"})),
            ("/object", json!("chat.completion.chunk")),
            ("/choices/0/index", json!(1)),
            ("/model", json!("other")),
            ("/choices/0/message/content", json!("  ")),
            ("/choices/0/message/role", json!("user")),
            ("/choices/0/finish_reason", json!(null)),
            ("/usage", json!(null)),
            ("/usage/total_tokens", json!(5)),
            ("/usage/prompt_tokens", json!(u64::MAX)),
            (
                "/usage",
                json!({"prompt_tokens":2,"completion_tokens":4,"total_tokens":6,
                "prompt_tokens_details":{"cached_tokens":3}}),
            ),
            (
                "/usage",
                json!({"prompt_tokens":2,"completion_tokens":4,"total_tokens":6,
                "completion_tokens_details":{"reasoning_tokens":5}}),
            ),
            (
                "/usage",
                json!({"prompt_tokens":2,"completion_tokens":5,"total_tokens":7}),
            ),
            (
                "/usage",
                json!({"prompt_tokens":2,"completion_tokens":0,"total_tokens":2}),
            ),
        ] {
            let mut altered = valid.clone();
            *altered.pointer_mut(path).unwrap() = bad;
            assert_eq!(
                chat.receipt("bc_test", &serde_json::to_vec(&altered).unwrap())
                    .unwrap_err()
                    .status,
                502
            );
        }
    }

    #[tokio::test]
    async fn relay_receives_only_the_ledger_id_and_revoked_keys_cannot_connect() {
        use tokio::net::TcpListener;
        let database = crate::test_database::acquire();
        let db = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&database.url)
            .await
            .unwrap();
        sqlx::query("CREATE TEMP TABLE api_keys(key_id text,account text,status text,hash text)")
            .execute(&db)
            .await
            .unwrap();
        requests::tests::schema(&db).await;
        let key = format!("{}.{}", "a".repeat(32), "b".repeat(64));
        let bearer = format!("Bearer {key}");
        sqlx::query("INSERT INTO api_keys VALUES ($1,'a','active',encode($2,'hex'))")
            .bind(key_id(&key))
            .bind(digest(&SHA256, key.as_bytes()).as_ref())
            .execute(&db)
            .await
            .unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut state = crate::test_state(db, false);
        state.port = listener.local_addr().unwrap().port();
        let expected = request_id("a", Some("opaque")).unwrap();
        let relay = async {
            let (socket, _) = listener.accept().await.unwrap();
            let handler = hyper::service::service_fn(|req: Request<hyper::body::Incoming>| async {
                assert_eq!(req.headers()["idempotency-key"], expected);
                assert_eq!(req.uri().path(), "/v1/chat/completions");
                assert_eq!(
                    to_bytes(Body::new(req.into_body()), 256).await.unwrap(),
                    "{\"stream\":true}"
                );
                Ok::<_, std::convert::Infallible>(
                    Response::builder()
                        .header("content-type", "text/event-stream")
                        .header("x-request-id", "untrusted")
                        .body(Body::from("data: [DONE]\n\n"))
                        .unwrap(),
                )
            });
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(socket), handler)
                .await
                .unwrap();
        };
        let customer = async {
            let reply = api(
                &state,
                Endpoint::Chat,
                Some(&bearer),
                Some("opaque"),
                Bytes::from_static(br#"{"stream":true}"#),
            )
            .await
            .unwrap();
            assert_eq!(reply.headers()["x-request-id"], expected);
            assert_eq!(reply.headers()["content-type"], "text/event-stream");
            assert_eq!(
                to_bytes(reply.into_body(), 256).await.unwrap(),
                "data: [DONE]\n\n"
            );
            requests::tests::verify_replays(&state, &bearer, &expected).await;
        };
        timeout(Duration::from_secs(5), async {
            tokio::join!(relay, customer);
        })
        .await
        .unwrap();
        let trial = serde_json::to_vec(&json!({"key":key,"model":"m","prompt":"p","max_tokens":4}))
            .unwrap();
        assert_eq!(play(&state, "other", &trial).await.unwrap_err().status, 401);
        let wrong = format!("Bearer {}.{}", "a".repeat(32), "c".repeat(64));
        assert_eq!(
            api(&state, Endpoint::Models, Some(&wrong), None, Bytes::new())
                .await
                .unwrap_err()
                .status,
            401
        );
        for status in ["disabled", "revoked"] {
            sqlx::query("UPDATE api_keys SET status=$1")
                .bind(status)
                .execute(&state.identity)
                .await
                .unwrap();
            for endpoint in [Endpoint::Models, Endpoint::Chat] {
                assert_eq!(
                    api(&state, endpoint, Some(&bearer), None, Bytes::new())
                        .await
                        .unwrap_err()
                        .status,
                    401
                );
            }
            assert_eq!(play(&state, "a", &trial).await.unwrap_err().status, 401);
        }
        assert!(timeout(Duration::from_millis(30), listener.accept())
            .await
            .is_err());
    }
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
