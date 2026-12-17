//! Optional operation receipts. The secret can never be recovered from a receipt.
use super::{bridge, send, transact, Action, Fault, Region, Request, Session};
use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub(crate) struct Features {
    pub(crate) signed: bool,
    identity_v2: bool,
}
pub(crate) async fn features() -> Result<Features, Fault> {
    let request = Request {
        id: 0,
        path: "/console/v1/features".into(),
        method: "GET",
        csrf: None,
        body: None,
    };
    match send(request).await {
        Some((200, body)) => serde_json::from_str(&body).map_err(|_| Fault::Protocol),
        _ => Err(Fault::Protocol),
    }
}

#[derive(Default)]
pub(super) struct Identity {
    registration: Option<(String, String)>,
    lookup: Option<(String, String)>,
    issued: Option<String>,
}
impl Identity {
    pub(super) fn blocked(&self) -> bool {
        self.lookup.is_some()
    }
    pub(super) fn prepare(&mut self, op: &mut Request, nonce: String) -> Result<(), Fault> {
        if nonce.len() != 36 || !nonce.bytes().all(|x| x.is_ascii_hexdigit() || x == b'-') {
            return Err(Fault::Protocol);
        }
        if op.path == "/console/v1/register" {
            let mut data: Value = serde_json::from_str(op.body.as_deref().ok_or(Fault::Invalid)?)
                .map_err(|_| Fault::Protocol)?;
            let username = data["username"].as_str().ok_or(Fault::Invalid)?;
            if self
                .registration
                .as_ref()
                .is_none_or(|(name, _)| name != username)
            {
                self.registration = Some((username.into(), nonce));
            }
            data["operation"] = json!(&self.registration.as_ref().ok_or(Fault::Invalid)?.1);
            op.path = "/console/v2/register".into();
            op.body = Some(data.to_string());
        } else if op.path == "/console/v1/keys" && op.method == "POST" && !self.blocked() {
            op.path = "/console/v2/keys".into();
            op.body = Some(json!({"operation":nonce}).to_string());
            self.lookup = Some((nonce, op.csrf.clone().ok_or(Fault::Unauthorized)?));
            self.issued = None;
        } else {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

pub(super) async fn upgrade(mut session: Signal<Session>, op: &mut Request) -> Result<(), Fault> {
    if op.method == "POST"
        && matches!(
            op.path.as_str(),
            "/console/v1/register" | "/console/v1/keys"
        )
        && features().await?.identity_v2
    {
        session.write().identity.prepare(op, bridge("id", ""))?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    key_id: Option<String>,
}

fn check(mut session: Signal<Session>) {
    let req = {
        let mut s = session.write();
        if s.waiting {
            return;
        }
        let Some((id, csrf)) = s.identity.lookup.as_ref() else {
            return;
        };
        let req = Request {
            id: 0,
            method: "POST",
            csrf: Some(csrf.clone()),
            path: "/console/v2/keys/receipt".into(),
            body: Some(json!({"operation":id}).to_string()),
        };
        s.waiting = true;
        req
    };
    spawn(async move {
        let result = send(req).await.and_then(|(code, body)| {
            if code != 200 {
                return None;
            }
            serde_json::from_str::<Receipt>(&body)
                .ok()?
                .key_id
                .filter(|k| k.len() == 32 && k.bytes().all(|x| x.is_ascii_hexdigit()))
        });
        let error = if result.is_some() {
            transact(session, Action::Keys(0)).await.err()
        } else {
            Some(Fault::Protocol)
        };
        let mut s = session.write();
        s.identity.issued = result;
        s.waiting = false;
        s.error = error;
    });
}
pub(super) fn recovery(mut session: Signal<Session>, r: Region, s: &Session) -> Element {
    if !s.identity.blocked() {
        return rsx! {};
    }
    let label = r.w;
    rsx! {div{class:"prompt",id:"receipt",
        if let Some(key)=s.identity.issued.as_deref(){
            p{{if r.code.starts_with("zh"){"密钥已签发。明文无法恢复，请核对并撤销这把密钥。"}else{"Key issued. The secret cannot be retrieved. Verify and revoke this key."}}}
            code{dir:"ltr","{key}"}
        }else{
            p{"{label.duplicate}"}
            button{class:"primary",disabled:s.waiting,onclick:move|_|check(session),"{label.refresh}"}
        }
        button{class:"outline",disabled:s.waiting,onclick:move|_|session.write().identity=Identity::default(),"{label.close}"}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn op(route: &str) -> Request {
        Request {
            id: 7,
            method: "POST",
            csrf: Some("proof".into()),
            body: Some(json!({"username":"alice"}).to_string()),
            path: format!("/console/v1/{route}"),
        }
    }
    #[test]
    fn no_duplicate_key_request_after_a_lost_reply() {
        let mut id = Identity::default();
        let mut req = op("keys");
        id.prepare(&mut req, "a".repeat(36)).unwrap();
        assert_eq!(req.path, "/console/v2/keys");
        assert!(id.prepare(&mut op("keys"), "b".repeat(36)).is_err());
        assert!(serde_json::from_str::<Receipt>(r#"{"key_id":null,"plaintext":"no"}"#).is_err());
    }
    #[test]
    fn registration_reuses_operation_without_storing_password() {
        let mut id = Identity::default();
        let mut old = op("register");
        let mut new = op("register");
        id.prepare(&mut old, "a".repeat(36)).unwrap();
        id.prepare(&mut new, "b".repeat(36)).unwrap();
        assert_eq!(old.body, new.body);
        assert_eq!(new.path, "/console/v2/register");
    }
}
