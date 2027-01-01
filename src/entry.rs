//! HTTPS request boundaries for the customer and operator sites.
use crate::{customer, identity_v2, ops, session, Actor, ApiError, State};
use axum::{
    body::{to_bytes, Body},
    http::{request::Parts, HeaderMap, HeaderValue, Request, StatusCode},
    response::Response,
};
use hyper::body::Incoming;
use serde_json::{json, Value};
use std::time::Duration;

type Reply = Result<Response, ApiError>;

fn error(status: u16, kind: &'static str) -> ApiError {
    ApiError::new(status, kind)
}

fn response(mime: &'static str, body: impl Into<Body>) -> Response {
    let mut res = Response::new(body.into());
    res.headers_mut()
        .insert("content-type", HeaderValue::from_static(mime));
    res
}
fn data(value: &Value) -> Response {
    response("application/json; charset=utf-8", value.to_string())
}

fn secure(mut res: Response) -> Response {
    for (name, value) in [
        ("cache-control", "no-store"),
        (
            "content-security-policy",
            "default-src 'none'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'",
        ),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-resource-policy", "same-origin"),
        ("cross-origin-opener-policy", "same-origin"),
        ("x-frame-options", "DENY"),
        (
            "permissions-policy",
            "camera=(), microphone=(), geolocation=()",
        ),
    ] {
        res.headers_mut()
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    res
}

pub(crate) fn single<'a>(headers: &'a HeaderMap, key: &str) -> Result<Option<&'a str>, ApiError> {
    let mut values = headers.get_all(key).iter();
    let val = values.next();
    if values.next().is_some() {
        return Err(error(400, "ambiguous_header"));
    }
    val.map(|v| v.to_str().map_err(|_| error(400, "invalid_header")))
        .transpose()
}
fn cookie_name(ops: bool) -> &'static str {
    if ops {
        "__Host-bc_ops"
    } else {
        "__Host-bc_session"
    }
}
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, ApiError> {
    let mut parts = single(headers, "cookie")?
        .unwrap_or_default()
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .filter_map(|(key, v)| (key == name).then_some(v));
    let token = parts.next();
    if parts.next().is_some() {
        return Err(error(400, "ambiguous_cookie"));
    }
    Ok(token)
}
fn attach(mut reply: Response, name: &str, token: &str) -> Reply {
    let age = if token.is_empty() { 0 } else { 43200 };
    let line = format!("{name}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={age}");
    reply.headers_mut().insert(
        "set-cookie",
        HeaderValue::from_str(&line).map_err(|_| error(503, "unavailable"))?,
    );
    Ok(reply)
}
fn me(user: &Actor, csrf: &str) -> Response {
    data(&json!({"account":user.account,"role":user.role,"username":user.username,"csrf":csrf}))
}

fn check_host(request: &Parts, origin: &str) -> Result<(), ApiError> {
    let headers = &request.headers;
    let host = single(headers, "host")?.ok_or_else(|| error(400, "invalid_host"))?;
    if Some(host) != origin.strip_prefix("https://") || request.uri.authority().is_some() {
        return Err(error(421, "invalid_host"));
    }
    Ok(())
}
fn check<'a>(request: &'a Parts, origin: &str) -> Result<Option<&'a str>, ApiError> {
    check_host(request, origin)?;
    let headers = &request.headers;
    let site = single(headers, "sec-fetch-site")?;
    let from = single(headers, "origin")?;
    let write = request.method != "GET";
    if !matches!(site, None | Some("same-origin" | "none"))
        || from.is_some_and(|o| o != origin)
        || (write && from.is_none())
    {
        return Err(error(403, "invalid_origin"));
    }
    let csrf = single(headers, "x-console-csrf")?;
    if write {
        if !matches!(request.method.as_str(), "POST" | "DELETE" | "PUT") {
            return Err(error(405, "method_not_allowed"));
        }
        if !single(headers, "content-type")?.is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(error(415, "json_required"));
        }
        if csrf.is_none_or(str::is_empty) {
            return Err(error(403, "invalid_csrf"));
        }
    }
    Ok(csrf)
}

fn hex_id(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn target(ops: bool, path: &str, body: &[u8]) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ring::digest::{digest, SHA256};
    if !ops
        && !matches!(
            path,
            "/keys/disable" | "/keys/revoke" | "/settings/customer-type"
        )
    {
        return String::new();
    }
    let fields: &[&str] = match path {
        "/reports/failures" => &["account"],
        "/reports/official" => &["platform", "model"],
        "/credits" => &["account", "credit_id"],
        "/approvals/request" => &[
            "action",
            "account",
            "credit_id",
            "request_id",
            "reference",
            "amount",
            "amount_nanos",
            "hold_id",
        ],
        "/operators/profile" => &["account", "profile", "revision"],
        "/accounts/status" => &["account", "enabled"],
        "/token-gate" => &["paused", "revision"],
        "/keys/disable" | "/keys/revoke" | "/keys/limits" => &["account", "key_id"],
        "/catalog" => &["model", "channel", "status"],
        "/holds/settle" | "/holds/release" => {
            &["account", "request_id", "reference", "amount_nanos"]
        }
        "/alerts/ack"
        | "/approvals/confirm"
        | "/approvals/reject"
        | "/approvals/recover"
        | "/price-reviews/confirm"
        | "/price-reviews/reject" => &["id"],
        "/settings/customer-type" => &["customer_type"],
        _ => return String::new(),
    };
    let Ok(obj) = serde_json::from_slice::<Value>(body) else {
        return String::new();
    };
    fields
        .iter()
        .filter_map(|field| {
            let value = obj.get(*field)?;
            let number;
            let text = match value {
                Value::Number(n) if *field == "revision" && n.is_i64() => {
                    number = n.to_string();
                    number.as_str()
                }
                Value::String(s) => s.as_str(),
                Value::Bool(v) => {
                    if *v {
                        "true"
                    } else {
                        "false"
                    }
                }
                Value::Null | Value::Number(_) | Value::Array(_) | Value::Object(_) => return None,
            };
            let typed = match *field {
                "key_id" => hex_id(text),
                "account" => {
                    ops && (text.strip_prefix("u_").is_some_and(hex_id)
                        || text.strip_prefix("ops_").is_some_and(hex_id))
                }
                "profile" => matches!(
                    text,
                    "auditor" | "catalog" | "support" | "finance" | "disabled"
                ),
                "revision" => value.is_i64(),
                "action" => matches!(text, "credits" | "holds/settle" | "holds/release"),
                "customer_type" => matches!(text, "cheapest" | "stable" | "quality"),
                "enabled" | "paused" => value.is_boolean(),
                "status" => matches!(text, "listed" | "delisted"),
                _ => false,
            };
            if typed {
                return Some(format!("{field}={text}"));
            }
            if !ops {
                return None;
            }
            let proof = URL_SAFE_NO_PAD.encode(digest(&SHA256, text.as_bytes()));
            Some(format!("{field}#sha256={proof}"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

async fn pending(
    state: &State,
    actor: Option<&Actor>,
    path: &str,
    body: &[u8],
) -> Result<i64, ApiError> {
    let action = match path {
        "/register" => "register",
        "/session" if actor.is_some() => "logout",
        "/session" => "login",
        "/token-gate" | "/alerts/ack" if state.ops => &path[1..],
        "/request-trace" if state.ops => "request-trace",
        "/v2/register"
        | "/v2/keys"
        | "/v2/keys/receipt"
        | "/reports/official"
        | "/reports/audit"
        | "/reports/failures"
        | "/credits"
        | "/approvals/request"
        | "/approvals/confirm"
        | "/approvals/reject"
        | "/approvals/recover"
        | "/operators/profile"
        | "/accounts/status"
        | "/keys/disable"
        | "/keys/revoke"
        | "/keys/limits"
        | "/keys"
        | "/catalog"
        | "/holds/settle"
        | "/holds/release"
        | "/price-reviews/confirm"
        | "/price-reviews/reject"
        | "/deployments/confirm"
        | "/play"
        | "/payments"
        | "/settings/customer-type" => &path[1..],
        _ => return Err(error(404, "not_found")),
    };
    let role = if state.ops { "admin" } else { "customer" };
    Ok(sqlx::query_scalar("INSERT INTO console_audit(account,role,action,target,status) VALUES($1,$2,$3,$4,0) RETURNING id")
        .bind(actor.map_or("",|a|a.account.as_str())).bind(role).bind(action).bind(target(state.ops,path,body))
        .fetch_one(&state.db).await?)
}
async fn finish(state: &State, id: i64, user: Option<&Actor>, status: u16) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE console_audit SET account=COALESCE($1,account),status=$2 WHERE id=$3 AND status=0",
    )
    .bind(user.map(|u| u.account.as_str()))
    .bind(i32::from(status))
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(())
}

fn unique_fields(body: &[u8]) -> Result<(), ApiError> {
    use serde::de::{self, Deserializer, IgnoredAny, MapAccess, Visitor};
    struct Fields;
    impl<'de> Visitor<'de> for Fields {
        type Value = ();
        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("a JSON object with distinct field names")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
            let mut names = std::collections::HashSet::new();
            while let Some(key) = map.next_key::<String>()? {
                if !names.insert(key) {
                    return Err(de::Error::custom("duplicate field"));
                }
                map.next_value::<IgnoredAny>()?;
            }
            Ok(())
        }
    }
    let mut stream = serde_json::Deserializer::from_slice(body);
    stream
        .deserialize_map(Fields)
        .and_then(|()| stream.end())
        .map_err(|_| error(400, "invalid_request"))
}

async fn api(state: &State, req: &Parts, path: &str, csrf: Option<&str>, body: &[u8]) -> Reply {
    let v2 = path.starts_with("/v2/");
    let query = req.uri.query().unwrap_or_default();
    let method = req.method.as_str();
    let write = method != "GET";
    let name = cookie_name(state.ops);
    let old = cookie(&req.headers, name)?;
    let interactive = match single(&req.headers, "x-console-background")? {
        None => true,
        Some("1") if !write && !state.ops && csrf.is_some() => false,
        Some(_) => return Err(error(400, "invalid_request")),
    };
    if (v2 && req.uri.query().is_some())
        || (write && !query.is_empty())
        || (!write && !body.is_empty())
        || (path == "/session" && !query.is_empty())
    {
        return Err(error(400, "invalid_request"));
    }
    if method == "POST" && matches!(path, "/session" | "/register" | "/v2/register") {
        if csrf != Some("login") {
            return Err(error(403, "invalid_csrf"));
        }
        if state.ops && path == "/register" {
            return Err(error(403, "forbidden"));
        }
        let id = pending(state, None, path, body).await?;
        let result = if v2 {
            session::register_once(state, body).await
        } else {
            session::login(state, body, path == "/register").await
        };
        finish(
            state,
            id,
            result.as_ref().ok().map(|r| &r.0),
            result.as_ref().err().map_or(200, |e| e.status),
        )
        .await?;
        let (user, token, csrf) = result?;
        if let Some(old) = old {
            session::logout(state, old).await?;
        }
        return attach(me(&user, &csrf), name, &token);
    }
    let token = old.ok_or_else(|| error(401, "unauthorized"))?;
    let _permit = if !v2 && (write || state.ops) && (state.ops || path != "/play") {
        Some(state.mutation.lock().await)
    } else {
        None
    };
    let (user, session_csrf) = session::verify(state, token, csrf, interactive).await?;
    if path == "/session" && !write {
        return Ok(me(&user, &session_csrf));
    }
    if state.ops && method == "POST" {
        unique_fields(body)?;
    }
    let audit = if write || (state.ops && path == "/request-trace") {
        Some(pending(state, Some(&user), path, body).await?)
    } else {
        None
    };
    let result = if path == "/session" && method == "DELETE" {
        session::logout(state, token)
            .await
            .and_then(|()| attach(data(&json!({"ok":true})), name, ""))
    } else if v2 {
        identity_v2::keys(state, &user, token, body, path == "/v2/keys/receipt")
            .await
            .map(|v| data(&v))
    } else if state.ops {
        ops::dispatch(state, &user, method, path, query, body)
            .await
            .map(|v| data(&v))
    } else {
        customer::dispatch(state, &user, method, path, query, body)
            .await
            .map(|v| data(&v))
    };
    if let Some(id) = audit {
        finish(
            state,
            id,
            None,
            result.as_ref().err().map_or(200, |e| e.status),
        )
        .await?;
    }
    result
}

fn site_response(
    req: &Parts,
    origin: &str,
    assets: &crate::assets::Assets,
    ops: bool,
) -> Result<Option<Response>, ApiError> {
    if !matches!(req.method.as_str(), "GET" | "HEAD") {
        return Ok(None);
    }
    check_host(req, origin)?;
    let path = req.uri.path();
    if path.starts_with("/downloads/") && req.uri.query().is_some() {
        return Err(error(400, "invalid_request"));
    }
    let mut page = assets.page(path, ops, &req.headers);
    if req.method == "HEAD" {
        if page.is_none() && !ops && req.uri.query().is_none() {
            page = assets.get(path, false, &req.headers);
        }
        if let Some(response) = &mut page {
            *response.body_mut() = Body::empty();
        }
    }
    Ok(page)
}

async fn stripe_webhook(state: &State, req: &Parts, body: Incoming) -> Reply {
    check_host(req, &state.origin)?;
    if req.method != "POST" || req.uri.query().is_some() {
        return Err(error(405, "method_not_allowed"));
    }
    if !single(&req.headers, "content-type")?.is_some_and(|v| {
        v.split(';')
            .next()
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(error(415, "json_required"));
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(10),
        to_bytes(Body::new(body), 256 * 1024),
    )
    .await
    .map_err(|_| error(408, "read_timeout"))?
    .map_err(|_| error(413, "too_large"))?;
    crate::stripe::webhook(state, &req.headers, &bytes)
        .await
        .map(|v| data(&v))
}

#[cfg(target_os = "linux")]
pub(crate) async fn resource(state: &State, req: &Parts, body: Body, action: &str) -> Reply {
    check_host(req, &state.origin)?;
    if state.ops
        || req.method != "POST"
        || req.uri.query().is_some()
        || req.headers.contains_key("authorization")
        || single(&req.headers, "content-type")? != Some("application/json")
    {
        return Err(error(403, "receive_denied"));
    }
    let signature = single(&req.headers, "x-burncloud-device-signature")?;
    let web = action == "revoke" && signature.is_none() && req.headers.contains_key("cookie");
    if !web
        && ["origin", "cookie", "sec-fetch-site"]
            .iter()
            .any(|k| req.headers.contains_key(*k))
    {
        return Err(error(403, "receive_denied"));
    }
    let bytes = tokio::time::timeout(Duration::from_secs(5), to_bytes(body, 16 * 1024))
        .await
        .map_err(|_| error(408, "read_timeout"))?
        .map_err(|_| error(413, "too_large"))?;
    if web {
        let csrf = check(req, &state.origin)?;
        let token =
            cookie(&req.headers, cookie_name(false))?.ok_or_else(|| error(401, "unauthorized"))?;
        let (actor, _) = session::verify(state, token, csrf, true).await?;
        return customer::deploy::authority::retirement::cancel(&state.db, &actor.account, &bytes)
            .await
            .map(|v| data(&v));
    }
    let signature = signature.ok_or_else(|| error(401, "device_required"))?;
    customer::deploy::authority::dispatch(&state.db, &state.origin, action, signature, &bytes)
        .await
        .map(|v| data(&v))
}

async fn route(state: &State, request: Request<Incoming>) -> Reply {
    let (req, body) = request.into_parts();
    let path = req.uri.path();
    #[cfg(target_os = "linux")]
    if let Some(action) = path.strip_prefix("/node/v1/resources/") {
        return resource(state, &req, Body::new(body), action).await;
    }
    if !state.ops && path.starts_with("/v1/") {
        check_host(&req, &state.origin)?;
        let endpoint = crate::inference::Endpoint::route(&req.method, path)
            .ok_or_else(|| error(404, "not_found"))?;
        if req.uri.query().is_some()
            || single(&req.headers, "origin")?.is_some_and(|v| v != state.origin)
            || !matches!(
                single(&req.headers, "sec-fetch-site")?,
                None | Some("same-origin" | "none")
            )
        {
            return Err(error(403, "invalid_origin"));
        }
        if req.method == "POST"
            && !single(&req.headers, "content-type")?.is_some_and(|v| {
                v.split(';')
                    .next()
                    .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
            })
        {
            return Err(error(415, "json_required"));
        }
        let authorization = single(&req.headers, "authorization")?;
        let idempotency = single(&req.headers, "idempotency-key")?;
        let bytes =
            tokio::time::timeout(Duration::from_secs(10), to_bytes(Body::new(body), 2 << 20))
                .await
                .map_err(|_| error(408, "read_timeout"))?
                .map_err(|_| error(413, "too_large"))?;
        return crate::inference::api(state, endpoint, authorization, idempotency, bytes).await;
    }
    if let Some(page) = site_response(&req, &state.origin, &state.assets, state.ops)? {
        return Ok(page);
    }
    if !state.ops && req.method != "GET" && path == "/stripe/webhook" {
        return stripe_webhook(state, &req, body).await;
    }
    if !state.ops && req.method == "GET" && path == "/readyz" && req.uri.query().is_none() {
        if state.readiness.ready() && state.assets.has_page("/console/play/", false) {
            return Ok(data(&json!({"ready":true})));
        }
        return Err(error(503, "not_ready"));
    }
    let csrf = check(&req, &state.origin)?;
    if !state.ops
        && req.method == "GET"
        && matches!(path, "/console/v1/features" | "/console/v1/catalog")
        && req.uri.query().is_none()
    {
        let account = if let Some(token) = cookie(&req.headers, cookie_name(false))? {
            match session::verify(state, token, None, false).await {
                Ok((actor, _)) => Some(actor.account),
                Err(err) if err.status == 401 => None,
                Err(err) => return Err(err),
            }
        } else {
            None
        };
        if path == "/console/v1/catalog" {
            let viewer = account.as_deref().map(|a| (a, &state.identity));
            return Ok(data(&customer::site_catalog(&state.db, viewer).await?));
        }
        return Ok(data(
            &json!({"identity_v2":state.identity_v2,"signed":account.is_some()}),
        ));
    }
    if req.method == "GET" && req.uri.query().is_none() {
        if let Some(asset) = state.assets.get(path, state.ops, &req.headers) {
            return Ok(asset);
        }
    }
    let path = if let Some(route) = path.strip_prefix("/console/v2/") {
        if state.ops || !state.identity_v2 || req.method != "POST" {
            return Err(error(404, "not_found"));
        }
        match route {
            "register" => "/v2/register",
            "keys" => "/v2/keys",
            "keys/receipt" => "/v2/keys/receipt",
            _ => return Err(error(404, "not_found")),
        }
    } else {
        let prefix = if state.ops { "/ops/v1" } else { "/console/v1" };
        path.strip_prefix(prefix)
            .filter(|s| s.starts_with('/') && !s.starts_with("/v2/"))
            .ok_or_else(|| error(404, "not_found"))?
    };
    let bytes = tokio::time::timeout(Duration::from_secs(5), to_bytes(Body::new(body), 16 * 1024))
        .await
        .map_err(|_| error(408, "read_timeout"))?
        .map_err(|_| error(413, "too_large"))?;
    api(state, &req, path, csrf, &bytes).await
}
pub(crate) async fn handle(state: &State, request: Request<Incoming>) -> Response {
    secure(route(state, request).await.unwrap_or_else(|e| {
        let mut res = data(&json!({"error":e.kind}));
        *res.status_mut() =
            StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        res
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn head_matches_public_get_without_sending_bytes() {
        let root = std::env::temp_dir().join(format!("bc-head-{}", std::process::id()));
        crate::assets::write_live_site(&root);
        let origin = "https://example.org";
        let assets = crate::assets::Assets::load(Some(&root), origin).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        for path in [
            "/",
            "/models/?q=abc",
            "/pricing/",
            "/terms/",
            "/privacy/",
            "/contact/",
            "/start.js",
            "/pkg/burn_bg.wasm",
        ] {
            let mut req = Request::get(path)
                .header("host", "example.org")
                .header("accept-encoding", "gzip")
                .body(())
                .unwrap()
                .into_parts()
                .0;
            let serve = |parts: &Parts| {
                secure(
                    site_response(parts, origin, &assets, false)
                        .unwrap()
                        .unwrap(),
                )
            };
            let get = serve(&req);
            req.method = axum::http::Method::HEAD;
            let head = serve(&req);
            assert_eq!(head.status(), StatusCode::OK);
            assert_eq!(head.status(), get.status());
            assert_eq!(head.headers(), get.headers());
            let len = to_bytes(get.into_body(), 1 << 20).await.unwrap().len();
            assert!(len > 0);
            assert_eq!(head.headers()["content-length"], len.to_string());
            let etag = head.headers()["etag"].clone();
            assert!(to_bytes(head.into_body(), 0).await.unwrap().is_empty());
            req.headers.insert("if-none-match", etag);
            let cached = serve(&req);
            req.method = axum::http::Method::GET;
            assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
            assert_eq!(cached.headers(), serve(&req).headers());
            req.method = axum::http::Method::HEAD;
            assert!(site_response(&req, "https://other.org", &assets, false).is_err());
        }
    }
    fn login() -> Parts {
        Request::post("/console/v1/session")
            .header("host", "127.0.0.1:4567")
            .header("origin", "https://127.0.0.1:4567")
            .header("content-type", "application/json")
            .header("x-console-csrf", "login")
            .body(())
            .unwrap()
            .into_parts()
            .0
    }
    #[test]
    fn require_unambiguous_origin_and_csrf() {
        let origin = "https://127.0.0.1:4567";
        assert_eq!(check(&login(), origin), Ok(Some("login")));
        for key in ["host", "origin", "content-type", "x-console-csrf"] {
            let mut req = login();
            req.headers.remove(key);
            assert!(check(&req, origin).is_err());
            let mut req = login();
            req.headers.append(key, HeaderValue::from_static("other"));
            assert!(check(&req, origin).is_err());
        }
        assert!(check(&login(), "https://localhost:4567").is_err());
        let mut req = login();
        req.headers
            .insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(check(&req, origin).is_err());
    }
    #[test]
    fn reject_ambiguous_cookie() {
        let mut headers = HeaderMap::new();
        headers.insert("cookie", HeaderValue::from_static("a=first; a=second"));
        assert!(cookie(&headers, "a").is_err());
    }
    #[test]
    fn amount_cannot_appear_twice() {
        assert!(unique_fields(br#"{"amount":"1","credit_id":"valid"}"#).is_ok());
        assert!(unique_fields(br#"{"amount":"1","amount":"2"}"#).is_err());
        assert!(unique_fields(br#"{"amount":"1","amou\u006et":"2"}"#).is_err());
        assert!(unique_fields(br"{} {}").is_err());
    }
    #[test]
    fn audit_only_selected_fields() {
        let body =
            br#"{"password":"private","plaintext":"private","key_id":"k1","prefix":"private"}"#;
        assert_eq!(target(false, "/session", body), "");
        assert_eq!(target(false, "/keys/revoke", body), "");
        let invalid = br#"{"account":"private","credit_id":"private","key_id":"private"}"#;
        assert_eq!(target(false, "/credits", invalid), "");
        assert!(!target(true, "/credits", invalid).contains("private"));
        let valid = br#"{"key_id":"1234567890abcdef1234567890abcdef","account":"private"}"#;
        assert_eq!(
            target(false, "/keys/disable", valid),
            "key_id=1234567890abcdef1234567890abcdef"
        );
    }
    #[test]
    fn api_responses_stay_uncached() {
        let api = secure(data(&json!({"ok":true})));
        assert_eq!(api.headers()["cache-control"], "no-store");
        let mut page = Response::new(Body::empty());
        page.headers_mut().insert(
            "cache-control",
            HeaderValue::from_static("public, no-cache"),
        );
        let page = secure(page);
        assert_eq!(page.headers()["cache-control"], "public, no-cache");
    }
}
