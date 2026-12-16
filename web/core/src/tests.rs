use super::{Action, Client, Fault};
use serde_json::json;

const ID: &str = "12345678abcdef0012345678abcdef00";
const BALANCE: &str = r#"{"available":"-5000000000","held":"1","deposited":"9007199254740993"}"#;

fn session() -> String {
    json!({"role":"customer","username":"a-b","account":format!("u_{ID}"),"csrf":"X".repeat(43)})
        .to_string()
}

fn connected() -> Client {
    let mut c = Client::default();
    let req = c.request(Action::Session).unwrap();
    assert!(req.csrf.is_none());
    c.receive_for(req.id, 200, &session()).unwrap();
    c
}

#[test]
fn login_and_registration_accept_only_a_customer_session() {
    let mut c = Client::default();
    assert!(matches!(
        c.request(Action::Balance),
        Err(Fault::Unauthorized)
    ));
    let req = c
        .request(Action::Login {
            username: "a-b".into(),
            password: "abc1234\"567".into(),
        })
        .unwrap();
    assert_eq!(req.path, "/console/v1/session");
    assert_eq!(req.csrf.as_deref(), Some("login"));
    let body: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(body["password"], "abc1234\"567");
    assert_eq!(
        c.receive(200, &session().replace("customer", "admin")),
        Err(Fault::Protocol)
    );
    assert!(c.username().is_none());
    let req = c
        .request(Action::Register {
            username: "a-b".into(),
            password: "hello-world".into(),
        })
        .unwrap();
    assert_eq!(req.path, "/console/v1/register");
    c.receive(200, &session()).unwrap();
    assert_eq!(c.username(), Some("a-b"));
}

#[test]
fn csrf_follows_reads_and_logout_discards_the_view_before_any_reply() {
    let mut c = connected();
    assert_eq!(
        c.request(Action::Balance).unwrap().csrf,
        Some("X".repeat(43))
    );
    c.receive(200, BALANCE).unwrap();
    assert_eq!((c.available(), c.held()), (Some(-5_000_000_000), Some(1)));
    let logout = c.request(Action::Logout).unwrap();
    assert_eq!(logout.method, "DELETE");
    assert_eq!(logout.csrf, Some("X".repeat(43)));
    c.abort();
    assert!(c.available().is_none() && c.username().is_none());
}

#[test]
fn a_replaced_or_expired_cookie_removes_the_cached_view() {
    for (code, fault) in [(401, Fault::Unauthorized), (403, Fault::Forbidden)] {
        let mut c = connected();
        c.request(Action::Balance).unwrap();
        c.receive(200, BALANCE).unwrap();
        c.request(Action::Issue).unwrap();
        assert_eq!(c.receive(code, "secret"), Err(fault));
        assert!(c.username().is_none() && c.available().is_none());
    }
}

#[test]
fn stale_events_cannot_replace_a_newer_result_or_cancel_its_request() {
    let mut c = connected();
    let old = c.request(Action::Balance).unwrap();
    assert!(matches!(c.request(Action::Issue), Err(Fault::Busy)));
    c.abort_for(old.id);
    let fresh = c.request(Action::Balance).unwrap();
    c.abort_for(old.id);
    assert_eq!(c.receive_for(old.id, 401, ""), Err(Fault::Invalid));
    c.receive_for(fresh.id, 200, BALANCE).unwrap();
    assert_eq!(c.receive(200, BALANCE), Err(Fault::Invalid));
    assert_eq!(c.held(), Some(1));
}
