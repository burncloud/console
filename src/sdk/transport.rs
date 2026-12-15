//! Pinned HTTPS on loopback. A fresh connection serves exactly one request.
use super::{access_error, Api, Error, Site};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Bytes, client::conn::http1, header::SET_COOKIE, Request};
use hyper_util::rt::TokioIo;
use identity::errors::AccessError;
use rustls::{
    pki_types::{CertificateDer, ServerName},
    ClientConfig, RootCertStore,
};
use serde_json::{json, Value};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::TlsConnector;

pub(super) struct Connection {
    pub site: Site,
    port: u16,
    leaf: CertificateDer<'static>,
    tls: TlsConnector,
    cookie: String,
    csrf: String,
}

fn failed<E>(_: E) -> Error {
    Error::Unavailable
}

fn classify(status: u16) -> Error {
    match status {
        401 => Error::Unauthenticated,
        403 => Error::Forbidden,
        400 | 422 => Error::InvalidInput,
        409 => Error::Conflict,
        429 => access_error(&AccessError::RateLimited),
        _ => Error::Unavailable,
    }
}

fn token(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}

impl Connection {
    pub fn new(site: Site, port: u16, der: Vec<u8>) -> Api<Self> {
        if port == 0 {
            return Err(Error::InvalidInput);
        }
        let leaf = CertificateDer::from(der);
        let mut roots = RootCertStore::empty();
        roots.add(leaf.clone()).map_err(|_| Error::InvalidInput)?;
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self {
            site,
            port,
            leaf,
            tls: TlsConnector::from(Arc::new(config)),
            cookie: String::new(),
            csrf: "login".to_owned(),
        })
    }

    pub async fn login(&mut self, username: &str, password: &str) -> Api<String> {
        let (user, cookie) = self
            .exchange(
                "POST",
                "session",
                Some(json!({"username":username,"password":password})),
            )
            .await?;
        let key = match self.site {
            Site::Operator => "__Host-bc_ops=",
            Site::Customer => "__Host-bc_session=",
        };
        let secret = cookie
            .as_deref()
            .and_then(|c| c.strip_prefix(key))
            .and_then(|c| {
                c.strip_suffix("; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=43200")
            })
            .filter(|c| token(c))
            .ok_or(Error::Unavailable)?;
        self.cookie = format!("{key}{secret}");
        user["csrf"]
            .as_str()
            .filter(|s| token(s))
            .ok_or(Error::Unavailable)?
            .clone_into(&mut self.csrf);
        let actor = self.confirm_actor(&user, username).await;
        if actor.is_err() {
            let _ = self.call("DELETE", "session", Some(json!({}))).await;
            self.cookie.clear();
            self.csrf.clear();
        }
        actor
    }

    async fn confirm_actor(&self, user: &Value, username: &str) -> Api<String> {
        let role = match self.site {
            Site::Customer => "customer",
            Site::Operator => "admin",
        };
        if user["role"] != role
            || user["username"] != username.to_ascii_lowercase()
            || self.call("GET", "session", None).await? != *user
        {
            return Err(Error::Forbidden);
        }
        user["account"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or(Error::Unavailable)
    }

    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Api<Value> {
        let (answer, cookie) = self.exchange(method, path, body).await?;
        if cookie.is_some() && method != "DELETE" {
            return Err(Error::Unavailable);
        }
        Ok(answer)
    }

    async fn exchange(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Api<(Value, Option<String>)> {
        timeout(Duration::from_secs(20), self.request(method, path, body))
            .await
            .map_err(failed)?
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Api<(Value, Option<String>)> {
        let (host, base) = match self.site {
            Site::Customer => ("127.0.0.1", "console"),
            Site::Operator => ("localhost", "ops"),
        };
        let authority = format!("{host}:{}", self.port);
        let name = ServerName::try_from(host).map_err(failed)?;
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
            .await
            .map_err(failed)?;
        let stream = self.tls.connect(name, socket).await.map_err(failed)?;
        if stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|v| v.first())
            != Some(&self.leaf)
        {
            return Err(Error::Unavailable);
        }
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/{base}/v1/{path}"))
            .header("host", &authority)
            .header("origin", format!("https://{authority}"))
            .header("connection", "close")
            .header("content-type", "application/json")
            .header("x-console-csrf", &self.csrf);
        if !self.cookie.is_empty() {
            request = request.header("cookie", &self.cookie);
        }
        let message = request
            .body(Full::new(Bytes::from(
                body.map_or_default(|v| v.to_string()),
            )))
            .map_err(failed)?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(failed)?;
        let receive = async {
            let response = sender.send_request(message).await.map_err(failed)?;
            let status = response.status().as_u16();
            if status != 200 {
                return Err(classify(status));
            }
            let mut cookies = response.headers().get_all(SET_COOKIE).iter();
            let cookie = cookies
                .next()
                .map(|v| v.to_str().map(str::to_owned).map_err(failed))
                .transpose()?;
            if cookies.next().is_some() {
                return Err(Error::Unavailable);
            }
            let bytes = Limited::new(response.into_body(), 1_048_576)
                .collect()
                .await
                .map_err(failed)?
                .to_bytes();
            Ok((serde_json::from_slice(&bytes).map_err(failed)?, cookie))
        };
        tokio::pin!(receive);
        tokio::pin!(connection);
        tokio::select! {result=&mut receive=>result,_=&mut connection=>receive.await}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limit_classification_is_preserved() {
        assert_eq!(classify(429), Error::RateLimited);
        assert_eq!(access_error(&AccessError::RateLimited), Error::RateLimited);
        assert_eq!(classify(401), Error::Unauthenticated);
        assert_eq!(classify(503), Error::Unavailable);
    }
}
