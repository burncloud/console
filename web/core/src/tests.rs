use super::{Action, Client, Fault};
use crate::time::{
    UnixMillis,
    UsageWindow::{self, Last30Days, Last7Days, Today},
    UtcOffset,
};
use serde_json::json;

const ID: &str = "12345678abcdef0012345678abcdef00";
const BALANCE: &str = r#"{"available":"-5000000000","held":"1","deposited":"9007199254740993"}"#;
const NOW: UnixMillis = UnixMillis(864_000_000_000);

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

fn ledger(window: UsageWindow) -> Action {
    Action::Ledger {
        window,
        now: NOW,
        offset: UtcOffset::from_minutes(480).unwrap(),
    }
}

#[test]
fn top_up_requires_a_checkout_url() {
    let mut c = connected();
    let req = c.top_up("10.50").unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.path, "/console/v1/payments");
    c.receive_for(req.id, 200, r#"{"checkout_url":"https://checkout.stripe.com/c/pay/cs_test_1","currency":"USD","status":"open"}"#).unwrap();
    assert_eq!(
        c.take_checkout().as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_test_1")
    );
}

fn revoke(prefix: &str) -> Action {
    Action::Revoke {
        key_id: ID.to_owned(),
        prefix: prefix.to_owned(),
    }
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

#[test]
fn all_intervals_use_the_same_local_midnight_and_keep_their_own_totals() {
    let mut c = connected();
    let offset = UtcOffset::from_minutes(480).unwrap();
    for (window, days) in [(Today, 1), (Last7Days, 7), (Last30Days, 30)] {
        let req = c
            .request(Action::Usage {
                window,
                now: NOW,
                offset,
            })
            .unwrap();
        let since = 864_057_600_000_u64 - days * 86_400_000;
        assert_eq!(
            req.path,
            format!("/console/v1/usage?since={since}&until=864057600000")
        );
        let payload = json!({"requests":2,"unknown_requests":1,"input_tokens":"13",
            "cached_input_tokens":"3","output_tokens":"4","amount":days.to_string()});
        c.receive(200, &payload.to_string()).unwrap();
    }
    assert_eq!(
        [Today, Last7Days, Last30Days].map(|w| c.usage(w).unwrap().amount),
        [1, 7, 30]
    );
    let u = c.usage(Today).unwrap();
    assert_eq!(
        (
            u.unknown_requests,
            u.input_tokens,
            u.cached_input_tokens,
            u.output_tokens
        ),
        (1, 13, 3, 4)
    );
}

#[test]
fn non_integral_or_out_of_range_amounts_are_never_displayed() {
    let mut c = connected();
    for bad in ["-1.5", "+20", "2e4", "9223372036854775808", ""] {
        c.request(Action::Balance).unwrap();
        assert_eq!(
            c.receive(200, &BALANCE.replace("-5000000000", bad)),
            Err(Fault::Protocol)
        );
        assert!(c.available().is_none());
    }
}

#[test]
fn unknown_counts_and_pagination_survive_errors_without_reusing_a_foreign_window() {
    let mut c = connected();
    let page = json!({"entries":[{"at":NOW.0,"kind":"charge","amount":"9007199254740993",
        "reference":"test","status":"settled","basis":null,"model":null,
        "input_tokens":null,"cached_input_tokens":null,"output_tokens":null}],
        "next_cursor":"864000000000.9"})
    .to_string();
    let first = c.request(ledger(Today)).unwrap();
    c.receive(200, &page).unwrap();
    let row = &c.ledger()[0];
    assert_eq!(row.input_tokens, None);
    assert_eq!(row.amount, 9_007_199_254_740_993);
    let next = c.request(Action::NextLedger).unwrap();
    assert!(next.path.ends_with("&cursor=864000000000.9"));
    assert_eq!(c.receive(429, ""), Err(Fault::RateLimited));
    assert!(!c.has_prev() && c.has_next());
    c.request(Action::NextLedger).unwrap();
    assert_eq!(c.receive(200, &page), Err(Fault::Protocol));
    c.request(Action::NextLedger).unwrap();
    c.receive(200, r#"{"entries":[],"next_cursor":null}"#)
        .unwrap();
    assert!(c.has_prev() && !c.has_next());
    assert_eq!(c.request(Action::PrevLedger).unwrap().path, first.path);
    c.receive(200, &page).unwrap();
    c.request(ledger(Last7Days)).unwrap();
    assert!(c.ledger().is_empty() && !c.has_next() && !c.has_prev());
    assert_eq!(
        c.receive(200, &page.replace(".9", ".9&account=b")),
        Err(Fault::Protocol)
    );
}

#[test]
fn lookup_scopes_one_historical_charge_and_resets_pagination() {
    let mut c = connected();
    let reference = "req-1&x=2+%20#?";
    let action = || Action::FindRequest(reference.into());
    assert!(matches!(
        Client::default().request(action()),
        Err(Fault::Unauthorized)
    ));
    for bad in ["", "a b", "\r", "中文", &"x".repeat(256)] {
        assert!(matches!(
            c.request(Action::FindRequest(bad.into())),
            Err(Fault::Invalid)
        ));
    }
    let row = json!({"at":NOW.0,"kind":"charge","amount":"200000","reference":reference,
       "status":"settled","model":"sample","input_tokens":"1000","cached_input_tokens":"0",
       "output_tokens":"500","basis":{"version":"frozen","input":"100000000",
       "cached_input":"100000000","output":"200000000"}});
    let mut page = json!({"entries":[row],"next_cursor":"864000000000.9"});
    c.request(ledger(Today)).unwrap();
    c.receive(200, &page.to_string()).unwrap();
    assert!(c.has_next());
    let request = c.request(action()).unwrap();
    assert_eq!(
        request.path,
        "/console/v1/ledger?kind=charge&limit=1&request_id=req-1%26x%3D2%2B%2520%23%3F"
    );
    assert!(c.ledger().is_empty() && !c.has_next() && !c.has_prev());
    assert_eq!(c.receive(200, &page.to_string()), Err(Fault::Protocol));
    page["next_cursor"] = json!(null);
    c.request(action()).unwrap();
    c.receive(200, &page.to_string()).unwrap();
    let entry = &c.ledger()[0];
    let rates = entry.basis.as_ref().unwrap();
    assert_eq!(rates.version, "frozen");
    assert_eq!(
        entry.amount,
        (entry.input_tokens.unwrap() * rates.input + entry.output_tokens.unwrap() * rates.output)
            / 1_000_000
    );
    c.request(action()).unwrap();
    page["entries"][0]["reference"] = json!("someone-else");
    assert_eq!(c.receive(200, &page.to_string()), Err(Fault::Protocol));
    assert!(c.ledger().is_empty());
    c.request(action()).unwrap();
    c.receive(200, r#"{"entries":[],"next_cursor":null}"#)
        .unwrap();
    assert!(c.ledger().is_empty());
    assert!(!c
        .request(ledger(Today))
        .unwrap()
        .path
        .contains("request_id"));
}

#[test]
fn key_plaintext_is_only_obtainable_once_and_must_match_its_id() {
    let mut c = connected();
    let key = format!("{ID}.{}", "a".repeat(64));
    let response = json!({"key_id":ID,"prefix":"12345678","plaintext":key}).to_string();
    c.request(Action::Issue).unwrap();
    assert_eq!(
        c.receive(
            200,
            &response.replace(&key, &format!("{}.{}", "b".repeat(32), "a".repeat(64)))
        ),
        Err(Fault::Protocol)
    );
    assert!(c.take_plaintext().is_none());
    c.request(Action::Issue).unwrap();
    c.receive(200, &response).unwrap();
    assert_eq!(c.take_plaintext(), Some(key));
    assert!(c.take_plaintext().is_none());
}

#[test]
fn revocation_binds_both_the_listed_key_id_and_typed_prefix() {
    let mut c = connected();
    assert!(matches!(c.request(revoke("12345678")), Err(Fault::Invalid)));
    assert_eq!(
        c.request(Action::Keys(2)).unwrap().path,
        "/console/v1/keys?page=2"
    );
    let result = json!({"keys":[{"key_id":ID,"prefix":"12345678","status":"active","created_at":1}],"has_next":true});
    c.receive(200, &result.to_string()).unwrap();
    assert!(c.more_keys());
    assert_eq!(c.key_page(), 2);
    assert!(matches!(c.request(revoke("12345679")), Err(Fault::Invalid)));
    let req = c.request(revoke("12345678")).unwrap();
    assert_eq!(req.path, "/console/v1/keys/revoke");
    c.receive(200, r#"{"status":"revoked"}"#).unwrap();
    assert_eq!(c.keys()[0].status, "revoked");
    assert!(matches!(c.request(revoke("12345678")), Err(Fault::Invalid)));
}

#[test]
fn prices_reject_unknown_fields_duplicate_pairs_and_invalid_cache_prices() {
    let mut c = connected();
    let row = json!({"model":"m","channel":"a","input":"9007199254740993","cached_input":"1","cached_fallback":false,"output":"1","effective_at":123});
    let req = c.request(Action::Prices).unwrap();
    assert_eq!(req.path, "/console/v1/prices");
    c.receive(200, &json!({"prices":[row]}).to_string())
        .unwrap();
    assert_eq!(c.prices()[0].input, 9_007_199_254_740_993);
    for bad in [
        json!([row, row]),
        json!([{"model":"m"}]),
        json!([{ "model":"m","channel":"a","input":"1","cached_input":"2","cached_fallback":false,"output":"1","effective_at":123 }]),
    ] {
        c.request(Action::Prices).unwrap();
        assert_eq!(
            c.receive(200, &json!({"prices":bad}).to_string()),
            Err(Fault::Protocol)
        );
        assert!(c.prices().is_empty());
    }
    for (field, value) in [
        ("fallback", json!(false)),
        ("cached_fallback", json!(true)),
        ("output", json!("0")),
        ("input", json!(2.5)),
        ("channel", json!("\n")),
    ] {
        let mut invalid = row.clone();
        invalid[field] = value;
        c.request(Action::Prices).unwrap();
        assert_eq!(
            c.receive(200, &json!({"prices":[invalid]}).to_string()),
            Err(Fault::Protocol)
        );
    }
}

#[test]
fn preference_requires_read_and_mismatched_response_requires_reconciliation() {
    use super::Preference::{Cheapest, Quality, Stable};
    let mut c = connected();
    assert!(matches!(
        c.request(Action::SetPreference(Quality)),
        Err(Fault::Invalid)
    ));
    let current = r#"{"customer_type":"stable"}"#;
    c.request(Action::Preference).unwrap();
    c.receive(200, current).unwrap();
    assert_eq!(c.preference(), Some(Stable));
    assert!(matches!(
        c.request(Action::SetPreference(Stable)),
        Err(Fault::Invalid)
    ));
    let r = c.request(Action::SetPreference(Cheapest)).unwrap();
    assert_eq!(r.method, "PUT");
    assert_eq!(r.path, "/console/v1/settings/customer-type");
    assert_eq!(r.csrf, Some("X".repeat(43)));
    assert_eq!(r.body.as_deref(), Some(r#"{"customer_type":"cheapest"}"#));
    assert_eq!(c.receive(200, current), Err(Fault::Protocol));
    assert_eq!(c.preference(), None);
    assert!(matches!(
        c.request(Action::SetPreference(Cheapest)),
        Err(Fault::Invalid)
    ));
}

#[test]
fn disable_only_the_selected_active_key_and_confirm_the_server_status() {
    let mut c = connected();
    let disable = || Action::Disable {
        key_id: ID.into(),
        prefix: ID[..8].into(),
    };
    assert!(matches!(c.request(disable()), Err(Fault::Invalid)));
    c.request(Action::Keys(0)).unwrap();
    c.receive(200,&json!({"keys":[{"key_id":ID,"prefix":ID[..8],"status":"active","created_at":1}],"has_next":false}).to_string()).unwrap();
    assert_eq!(
        c.request(disable()).unwrap().path,
        "/console/v1/keys/disable"
    );
    assert_eq!(
        c.receive(200, r#"{"status":"revoked"}"#),
        Err(Fault::Protocol)
    );
    c.request(disable()).unwrap();
    c.receive(200, r#"{"status":"disabled"}"#).unwrap();
    assert_eq!(c.keys()[0].status, "disabled");
    assert!(matches!(c.request(disable()), Err(Fault::Invalid)));
    assert!(matches!(c.request(revoke(&ID[..8])), Err(Fault::Invalid)));
}
