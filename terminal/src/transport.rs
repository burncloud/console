//! HTTPS to two distinct loopback listeners. No proxy, redirects or write retries.
use crate::client::{operations::Transport, Fault};
use crate::flow::Controller;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::Bytes,
    client::conn::http1,
    header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN, SET_COOKIE},
    Request,
};
use hyper_util::rt::TokioIo;
use rustls::{
    pki_types::{CertificateDer, ServerName},
    ClientConfig, RootCertStore,
};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use tokio::{net::TcpStream, runtime::Runtime, time::timeout};
use tokio_rustls::TlsConnector;

/// Capability for one of two independent origins.
#[derive(Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum Site {
    /// Customer site.
    Customer,
    /// Operator site.
    Operator,
}

impl Site {
    fn host(self) -> &'static str {
        match self {
            Self::Customer => "127.0.0.1",
            Self::Operator => "localhost",
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::Customer => "/console/v1/",
            Self::Operator => "/ops/v1/",
        }
    }
    fn cookie(self) -> &'static str {
        match self {
            Self::Customer => "__Host-bc_session",
            Self::Operator => "__Host-bc_ops",
        }
    }
    fn route(self, path: &str) -> Result<&str, Fault> {
        let (target, query) = path.split_once('?').unwrap_or((path, ""));
        let endpoint = Some(target)
            .and_then(|s| s.strip_prefix(self.prefix()))
            .ok_or(Fault::Invalid)?;
        if endpoint.is_empty()
            || !query.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || b"-_=.&".contains(&b)
                    || (target == "/ops/v1/stats" && b"/:".contains(&b))
            })
            || !target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_/".contains(&b))
        {
            return Err(Fault::Invalid);
        }
        Ok(endpoint)
    }
    fn parse_cookie(self, line: &str) -> Result<String, Fault> {
        let (key, value) = line.split_once('=').ok_or(Fault::Protocol)?;
        let (value, attributes) = value.split_once(';').ok_or(Fault::Protocol)?;
        let age = if value.is_empty() { 0 } else { 43200 };
        if key != self.cookie()
            || (!value.is_empty() && value.len() != 43)
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || attributes != format!(" Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={age}")
        {
            return Err(Fault::Protocol);
        }
        Ok(value.to_owned())
    }
}

/// Local, certificate-pinned connection factory. Does not hold credentials.
pub struct Local {
    runtime: Runtime,
    tls: TlsConnector,
    leaf: CertificateDer<'static>,
    customer: u16,
    operator: u16,
    routes: std::cell::RefCell<std::collections::BTreeSet<String>>,
    pub(crate) hint: Option<String>,
}

impl Local {
    /// Load exactly one locally generated certificate. Connections still validate name and time.
    ///
    /// # Errors
    /// Invalid ports, certificate or runtime setup.
    pub fn new(customer: u16, operator: u16, cert: Vec<u8>) -> Result<Self, Fault> {
        if customer == operator || customer == 0 || operator == 0 {
            return Err(Fault::Invalid);
        }
        let leaf = CertificateDer::from(cert);
        let mut roots = RootCertStore::empty();
        roots.add(leaf.clone()).map_err(|_| Fault::Invalid)?;
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| Fault::Protocol)?;
        Ok(Self {
            runtime,
            tls: TlsConnector::from(Arc::new(config)),
            leaf,
            customer,
            operator,
            routes: std::cell::RefCell::default(),
            hint: None,
        })
    }

    /// Display the launcher's temporary directory only. Never open any password file.
    pub fn credential_hint(&mut self, certificate: &std::path::Path) {
        self.hint = certificate
            .parent()
            .and_then(std::path::Path::parent)
            .and_then(std::path::Path::parent)
            .and_then(std::path::Path::to_str)
            .filter(|s| {
                s.strip_prefix("/tmp/burncloud-pg.").is_some_and(|name| {
                    name.len() == 12 && name.bytes().all(|b| b.is_ascii_alphanumeric())
                })
            })
            .map(str::to_owned);
    }
    /// The acceptance runner compares only successful methods and paths with the API contract.
    /// Paths contain no users or business identifiers. No query, header or body is retained.
    #[must_use]
    pub fn successful_routes(&self) -> Vec<String> {
        self.routes.borrow().iter().cloned().collect()
    }

    /// Each invocation creates an empty, origin-bound cookie jar.
    #[must_use]
    pub fn open(&self, site: Site) -> Session<'_> {
        Session {
            local: self,
            site,
            token: String::new(),
            proof: String::new(),
        }
    }

    /// Event runtime also used for terminal signals.
    #[must_use]
    pub const fn runtime(&self) -> &Runtime {
        &self.runtime
    }
}

/// In-memory authentication state. No credentials cross origins.
pub struct Session<'a> {
    local: &'a Local,
    site: Site,
    token: String,
    proof: String,
}

type Answer = Result<(u16, String), Fault>;

struct Wire<'a> {
    method: &'a str,
    path: &'a str,
    proof: Option<&'a str>,
    body: Option<&'a str>,
    background: bool,
}

impl Session<'_> {
    async fn request(&self, wire: &Wire<'_>) -> Result<(u16, String, Option<String>), Fault> {
        let port = match self.site {
            Site::Customer => self.local.customer,
            Site::Operator => self.local.operator,
        };
        let host = self.site.host();
        let authority = format!("{host}:{port}");
        let name = ServerName::try_from(host).map_err(|_| Fault::Invalid)?;
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| Fault::Protocol)?;
        let stream = self
            .local
            .tls
            .connect(name, socket)
            .await
            .map_err(|_| Fault::Protocol)?;
        if stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|chain| chain.first())
            != Some(&self.local.leaf)
        {
            return Err(Fault::Protocol);
        }
        let mut builder = Request::builder()
            .method(wire.method)
            .uri(wire.path)
            .header(HOST, &authority)
            .header(ORIGIN, format!("https://{authority}"))
            .header("connection", "close")
            .header("cache-control", "no-store");
        if !self.token.is_empty() {
            builder = builder.header(COOKIE, format!("{}={}", self.site.cookie(), self.token));
        }
        if let Some(proof) = wire.proof {
            builder = builder.header("x-console-csrf", proof);
        }
        if wire.background && wire.method == "GET" {
            builder = builder.header("x-console-background", "1");
        }
        if wire.body.is_some() {
            builder = builder.header(CONTENT_TYPE, "application/json");
        }
        let message = builder
            .body(Full::new(Bytes::copy_from_slice(
                wire.body.unwrap_or_default().as_bytes(),
            )))
            .map_err(|_| Fault::Invalid)?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| Fault::Protocol)?;
        let receive = async {
            let response = sender
                .send_request(message)
                .await
                .map_err(|_| Fault::Protocol)?;
            if response.status().is_redirection() {
                return Err(Fault::Protocol);
            }
            let mut cookies = response.headers().get_all(SET_COOKIE).iter();
            let cookie = cookies
                .next()
                .map(|v| {
                    self.site
                        .parse_cookie(v.to_str().map_err(|_| Fault::Protocol)?)
                })
                .transpose()?;
            if cookies.next().is_some() {
                return Err(Fault::Protocol);
            }
            let status = response.status().as_u16();
            let bytes = Limited::new(response.into_body(), 1_048_576)
                .collect()
                .await
                .map_err(|_| Fault::Protocol)?
                .to_bytes();
            Ok((
                status,
                String::from_utf8(bytes.to_vec()).map_err(|_| Fault::Protocol)?,
                cookie,
            ))
        };
        tokio::pin!(connection);
        tokio::pin!(receive);
        tokio::select! {
            reply=&mut receive=>reply,
            _=&mut connection=>receive.await,
        }
    }

    fn exchange(&mut self, wire: &Wire<'_>) -> Answer {
        let route = self.site.route(wire.path)?;
        let (status, body, cookie) = self
            .local
            .runtime
            .block_on(async { timeout(Duration::from_secs(20), self.request(wire)).await })
            .map_err(|_| Fault::Protocol)??;
        let login = wire.method == "POST" && matches!(route, "session" | "register");
        let logout = wire.method == "DELETE" && route == "session";
        if (200..300).contains(&status) && login {
            let token = cookie.filter(|s| !s.is_empty()).ok_or(Fault::Protocol)?;
            let reply: serde_json::Value =
                serde_json::from_str(&body).map_err(|_| Fault::Protocol)?;
            let csrf = reply["csrf"]
                .as_str()
                .filter(|s| s.len() == 43)
                .ok_or(Fault::Protocol)?;
            csrf.clone_into(&mut self.proof);
            self.token = token;
        } else if logout || status == 401 {
            self.token = String::new();
            self.proof = String::new();
        } else if cookie.is_some() {
            return Err(Fault::Protocol);
        }
        if (200..300).contains(&status) && self.local.routes.borrow().len() < 64 {
            self.local.routes.borrow_mut().insert(format!(
                "{} {}{route}",
                wire.method,
                self.site.prefix()
            ));
        }
        Ok((status, body))
    }

    /// Complete all customer requests in order. The controller owns failure states.
    pub fn pump(&mut self, ui: &mut Controller) {
        while let Some(call) = ui.next_request() {
            let response = self.exchange(&Wire {
                method: call.method,
                path: &call.path,
                proof: call.csrf.as_deref(),
                body: call.body.as_deref(),
                background: ui.background(),
            });
            ui.receive(
                call.id,
                response.as_ref().ok().map(|(s, b)| (*s, b.as_str())),
            );
        }
    }

    /// Invalidate the customer session even when a dialog is open.
    ///
    /// # Errors
    /// The server could not confirm sign-out.
    pub fn close(&mut self) -> Result<(), Fault> {
        if self.token.is_empty() {
            return Ok(());
        }
        let proof = std::mem::take(&mut self.proof);
        let response = self.exchange(&Wire {
            method: "DELETE",
            path: &format!("{}session", self.site.prefix()),
            proof: Some(&proof),
            body: Some("{}"),
            background: false,
        });
        self.token = String::new();
        let (status, body) = response?;
        match status {
            401 => Ok(()),
            200 if serde_json::from_str::<serde_json::Value>(&body).ok()
                == Some(serde_json::json!({"ok":true})) =>
            {
                Ok(())
            }
            _ => Err(Fault::Protocol),
        }
    }
}

fn confirm_session(
    expected: &str,
    verification: Answer,
    close: impl FnOnce() -> Result<(), Fault>,
) -> Result<(), Fault> {
    let failure = match verification {
        Ok((200, body)) if expected == body => return Ok(()),
        Ok(_) => Fault::Protocol,
        Err(error) => error,
    };
    close()?;
    Err(failure)
}

impl Transport for Session<'_> {
    fn send(&mut self, method: &str, path: &str, csrf: &str, body: Option<&str>) -> Answer {
        if self.site != Site::Operator {
            return Err(Fault::Forbidden);
        }
        let reply = self.exchange(&Wire {
            method,
            path,
            proof: Some(csrf),
            body,
            background: false,
        })?;
        if method == "POST" && path == "/ops/v1/session" && reply.0 == 200 {
            let proof = self.proof.clone();
            let verification = self.exchange(&Wire {
                method: "GET",
                path,
                proof: Some(&proof),
                body: None,
                background: false,
            });
            confirm_session(&reply.1, verification, || self.close())?;
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origins_are_disjoint_and_reject_nonlocal_routes() {
        assert_eq!(Site::Customer.route("/console/v1/keys?page=1"), Ok("keys"));
        assert!(Site::Customer
            .route("/console/v1/ledger?cursor=1.23")
            .is_ok());
        for path in [
            "/console/v1/keys",
            "//invalid",
            "/ops/v1/../session",
            "/ops/v1/%2e",
            "/ops/v1/keys#x",
            "/ops/v1/keys\n",
        ] {
            assert_eq!(Site::Operator.route(path), Err(Fault::Invalid));
        }
    }
    #[test]
    fn cannot_accept_wrong_cookie_or_weak_attributes() {
        let cookie = format!(
            "__Host-bc_ops={}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=43200",
            "A".repeat(43)
        );
        assert!(Site::Operator.parse_cookie(&cookie).is_ok());
        assert!(Site::Customer.parse_cookie(&cookie).is_err());
        assert!(Site::Operator
            .parse_cookie(&cookie.replace("Secure; ", ""))
            .is_err());
        assert!(Site::Operator
            .parse_cookie(&cookie.replace('A', ";"))
            .is_err());
    }
    #[test]
    fn operator_login_closes_only_unverified_sessions() {
        let mut calls = 0;
        for response in [
            Err(Fault::Protocol),
            Ok((200, "different".into())),
            Ok((503, "ok".into())),
            Ok((200, "ok".into())),
        ] {
            let result = confirm_session("ok", response.clone(), || {
                calls += 1;
                Ok(())
            });
            assert_eq!(result.is_ok(), response == Ok((200, "ok".into())));
        }
        assert_eq!(calls, 3);
        assert_eq!(
            confirm_session("ok", Err(Fault::Protocol), || Err(Fault::Unauthorized)),
            Err(Fault::Unauthorized)
        );
    }
    #[test]
    fn reject_invalid_local_config() {
        assert!(Local::new(1, 1, Vec::new()).is_err());
        assert!(Local::new(1, 2, Vec::new()).is_err());
    }
}
