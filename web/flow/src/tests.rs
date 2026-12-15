use super::*;

const SESSION: &str = r#"{"role":"customer","account":"u_11111111111111111111111111111111","username":"alice","csrf":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
const KEYS: &str = r#"{"keys":[{"key_id":"11111111111111111111111111111111","prefix":"11111111","status":"active","created_at":123}],"has_next":false}"#;
const EMPTY: &str = r#"{"entries":[],"next_cursor":null}"#;
const USAGE: &str = r#"{"requests":1,"unknown_requests":0,"amount":"12","input_tokens":"13","cached_input_tokens":"0","output_tokens":"4"}"#;
const BALANCE: &str = r#"{"available":"-1","held":"0","deposited":"0"}"#;

fn screen() -> Controller {
    Controller::new(
        Lang::Zh,
        Clock {
            now: UnixMillis(1_800_000_000_000),
            offset: UtcOffset::from_minutes(480).unwrap(),
        },
    )
}
fn send(s: &mut Controller, key: char) {
    s.press(Input::Key(Key::Char(key)));
}
fn exchange(s: &mut Controller, path: &str, status: u16, body: &str) {
    let request = s.next_request().unwrap();
    assert!(request.path.starts_with(&format!("/console/v1/{path}")));
    s.receive(request.id, Some((status, body)));
}
fn complete(s: &mut Controller) {
    exchange(s, "balance", 200, BALANCE);
    for _ in 0..3 {
        exchange(s, "usage?", 200, USAGE);
    }
    exchange(s, "ledger?", 200, EMPTY);
}
fn logged_in() -> Controller {
    let mut s = screen();
    exchange(&mut s, "session", 200, SESSION);
    complete(&mut s);
    s
}
fn keys() -> Controller {
    let mut s = logged_in();
    send(&mut s, '2');
    exchange(&mut s, "keys?page=0", 200, KEYS);
    s
}

#[test]
fn credentials_and_timed_refresh() {
    let mut s = screen();
    exchange(&mut s, "session", 401, "");
    assert!(s.notice == Notice::Ready);
    s.press(Input::Register);
    s.paste("alice");
    s.press(Input::Tab);
    s.paste("bad\nclipboard");
    assert_eq!(s.login.password.len(), 0);
    s.paste("SafeInput_1L");
    s.press(Input::Enter);
    assert_eq!(s.login.password.len(), 0);
    exchange(&mut s, "register", 201, SESSION);
    exchange(&mut s, "session", 200, SESSION);
    complete(&mut s);
    assert_eq!(s.api.available(), Some(-1));
    s.clock.now.0 += 29_999;
    s.tick();
    assert!(!s.busy());
    s.clock.now.0 += 1;
    s.tick();
    assert!(s.busy());
    exchange(&mut s, "balance", 429, "");
    assert!(s.notice == Notice::RateLimited);
    assert!(!s.busy());
    send(&mut s, 'q');
    exchange(&mut s, "session", 200, r#"{"ok":true}"#);
    assert_eq!(s.api.username(), None);
    assert_eq!(s.api.available(), None);
}

#[test]
fn expired_clears_data_and_late_response_does_not_restore_it() {
    let mut s = logged_in();
    send(&mut s, 'r');
    let old = s.next_request().unwrap();
    send(&mut s, '2');
    let active = s.next_request().unwrap();
    s.receive(old.id, Some((200, BALANCE)));
    assert!(s.busy());
    s.receive(active.id, Some((403, "")));
    assert_eq!(s.api.username(), None);
    assert!(s.notice == Notice::Expired);
    assert_eq!(s.api.available(), None);
}

#[test]
fn key_needs_explicit_confirmation_and_disappears_after_ack() {
    let mut s = keys();
    send(&mut s, 'n');
    assert!(s.next_request().is_none());
    s.press(Input::Enter);
    let secret = format!("{}.{}", "1".repeat(32), "2".repeat(64));
    let body = format!(
        r#"{{"key_id":"{}","prefix":"11111111","plaintext":"{secret}"}}"#,
        "1".repeat(32)
    );
    exchange(&mut s, "keys", 201, &body);
    send(&mut s, 'q');
    s.press(Input::Key(Key::Esc));
    assert_eq!(s.secret(), Some(secret.as_str()));
    assert!(s.next_request().is_none());
    s.press(Input::Enter);
    assert!(s.secret().is_none());
    exchange(&mut s, "keys?page=0", 200, KEYS);
    send(&mut s, 'x');
    for c in "11111112".chars() {
        send(&mut s, c);
    }
    s.press(Input::Enter);
    assert!(s.next_request().is_none());
    s.press(Input::Backspace);
    send(&mut s, '1');
    s.press(Input::Enter);
    exchange(&mut s, "keys/revoke", 200, r#"{"status":"revoked"}"#);
    assert_eq!(s.api.keys()[0].status, "revoked");
    send(&mut s, 'x');
    assert!(matches!(s.modal, Modal::None));
}

#[test]
fn failed_write_does_not_retry() {
    let mut s = keys();
    send(&mut s, 'n');
    s.press(Input::Enter);
    let write = s.next_request().unwrap();
    send(&mut s, '1');
    s.receive(write.id, None);
    assert!(s.notice == Notice::CheckKeyList);
    assert!(!s.busy());
    assert_eq!(s.nav.page(), Page::Keys);
    send(&mut s, 'q');
    let logout = s.next_request().unwrap();
    assert!(s.api.keys().is_empty());
    s.receive(logout.id, None);
    assert!(s.notice == Notice::LogoutUnconfirmed);
}
#[test]
fn background_requests_do_not_keep_a_session_alive() {
    let mut s = logged_in();
    s.clock.now.0 += 30_000;
    s.tick();
    let r = s.next_request().unwrap();
    assert!(s.background() && r.csrf.is_some());
    s.clock.now.0 += 1_770_000;
    s.tick();
    let logout = s.next_request().unwrap();
    assert_eq!(logout.method, "DELETE");
    assert!(!s.background());
    assert!(s.api.username().is_none());
    s.receive(r.id, Some((200, BALANCE)));
    assert!(s.api.available().is_none());
    s.receive(logout.id, Some((200, r#"{"ok":true}"#)));
    assert!(!s.busy());
}

#[test]
fn key_is_removed_by_a_hard_deadline_or_hidden_tab() {
    for hide in [true, false] {
        let mut s = keys();
        send(&mut s, 'n');
        s.press(Input::Enter);
        let body = format!(
            r#"{{"key_id":"{}","prefix":"11111111","plaintext":"{}.{}"}}"#,
            "1".repeat(32),
            "1".repeat(32),
            "2".repeat(64)
        );
        exchange(&mut s, "keys", 201, &body);
        s.clock.now.0 += 59_999;
        s.tick();
        assert!(s.secret().is_some());
        if hide {
            s.hide_secret();
        } else {
            s.clock.now.0 += 1;
            s.tick();
        }
        assert!(s.secret().is_none());
        assert!(s.background());
        assert_eq!(s.next_request().unwrap().method, "GET");
    }
}

#[test]
fn login_masks_password_and_mouse_buttons_use_the_same_actions() {
    use crate::flow::view::{Click, Tone};
    let mut s = screen();
    exchange(&mut s, "session", 401, "");
    s.paste("alice");
    s.press(Input::Tab);
    s.paste("privatetest2099");
    let login = s.scene(18);
    assert!(login
        .labels
        .iter()
        .all(|l| !l.content.contains("privatetest")));
    assert!(login
        .labels
        .iter()
        .any(|l| l.content.starts_with("***") && l.tone == Tone::Focus));
    assert!(login.click(34, 12) == Some(Click::Input(Input::Register)));
    assert!(login.click(65, 7) == Some(Click::Input(Input::Password)));
}

#[test]
fn layout_remains_bounded_in_both_languages_and_on_both_pages() {
    use crate::flow::view::Click;
    let mut s = logged_in();
    let balance = s.scene(40);
    assert!(balance.click(46, 0) == Some(Click::Input(Input::Key(Key::Char('2')))));
    assert!(balance
        .labels
        .iter()
        .any(|l| l.content == "-0.000000" && l.right));
    for page in ['1', '2'] {
        if page == '2' {
            send(&mut s, '2');
            exchange(&mut s, "keys?page=0", 200, KEYS);
        }
        for _ in 0..2 {
            s.press(Input::Language);
            for _ in 0..2 {
                for h in [18, 20, 30, 42] {
                    let scene = s.scene(h);
                    assert!(scene
                        .labels
                        .iter()
                        .all(|l| l.row < h && l.col + l.width <= 78));
                    for (i, label) in scene.labels.iter().enumerate() {
                        for other in &scene.labels[(i + 1)..] {
                            assert!(
                                label.row != other.row
                                    || label.col + label.width <= other.col
                                    || other.col + other.width <= label.col
                            );
                        }
                    }
                }
                send(&mut s, '?');
            }
        }
    }
}

#[test]
fn hiding_while_creation_is_in_flight_never_reopens_the_secret() {
    let mut s = keys();
    send(&mut s, 'n');
    s.press(Input::Enter);
    let request = s.next_request().unwrap();
    s.hide_secret();
    let secret = format!("{}.{}", "1".repeat(32), "2".repeat(64));
    let body = format!(
        r#"{{"key_id":"{}","prefix":"11111111","plaintext":"{secret}"}}"#,
        "1".repeat(32)
    );
    s.receive_in_tab(request.id, Some((201, &body)), true);
    assert!(s.secret().is_none());
    assert!(s.background());
    assert!(s
        .scene(20)
        .labels
        .iter()
        .all(|l| !l.content.contains("22222222")));
    exchange(&mut s, "keys?page=0", 200, KEYS);
    assert!(s.secret().is_none());
}

#[test]
fn routing_write_needs_confirmation_and_a_fresh_read_after_transport_failure() {
    let mut s = logged_in();
    send(&mut s, '4');
    exchange(
        &mut s,
        "settings/customer-type",
        200,
        r#"{"customer_type":"stable"}"#,
    );
    s.press(Input::Row(1));
    s.press(Input::Enter);
    assert!(matches!(s.modal, Modal::None));
    s.press(Input::Row(2));
    s.press(Input::Enter);
    assert!(matches!(s.modal, Modal::Routing(Preference::Quality)));
    s.press(Input::Key(Key::Esc));
    assert!(!s.busy());
    s.press(Input::Enter);
    s.press(Input::Enter);
    let op = s.next_request().unwrap();
    assert_eq!(op.method, "PUT");
    assert_eq!(op.body.as_deref(), Some(r#"{"customer_type":"quality"}"#));
    s.receive(op.id, None);
    assert!(s.notice == Notice::CheckPreference);
    s.press(Input::Enter);
    assert!(!s.busy() && matches!(s.modal, Modal::None));
    send(&mut s, 'r');
    exchange(
        &mut s,
        "settings/customer-type",
        200,
        r#"{"customer_type":"quality"}"#,
    );
    assert_eq!(s.api.preference(), Some(Preference::Quality));
    s.press(Input::Row(0));
    s.press(Input::Enter);
    s.press(Input::Enter);
    exchange(
        &mut s,
        "settings/customer-type",
        200,
        r#"{"customer_type":"cheapest"}"#,
    );
    assert!(s.notice == Notice::Saved);
    send(&mut s, '1');
    complete(&mut s);
}

#[test]
fn model_prices_display_all_nine_digits_and_stop_polling() {
    let mut s = logged_in();
    send(&mut s, '3');
    let payload = r#"{"prices":[{"model":"m","channel":"a","input":"2500000001","cached_input":"2500000001","cached_fallback":true,"output":"1","effective_at":1000}]}"#;
    exchange(&mut s, "prices", 200, payload);
    let view = s.scene(18);
    for title in [
        "m",
        "a",
        "2.500000001 USD",
        "0.000000001 USD",
        "按普通输入价",
    ] {
        assert!(view.labels.iter().any(|l| l.content == title));
    }
    s.clock.now.0 += 40_000;
    s.tick();
    assert!(!s.busy());
    send(&mut s, '4');
    exchange(
        &mut s,
        "settings/customer-type",
        200,
        r#"{"customer_type":"stable"}"#,
    );
    for page in ['4', '3'] {
        if page == '3' {
            send(&mut s, page);
            exchange(&mut s, "prices", 200, payload);
        }
        for _ in 0..2 {
            s.press(Input::Language);
            for h in [18, 23, 42] {
                let scene = s.scene(h);
                for (i, l) in scene.labels.iter().enumerate() {
                    assert!(l.row < h && l.col + l.width <= 78);
                    assert!(scene.labels[i + 1..].iter().all(|o| l.row != o.row
                        || l.col + l.width <= o.col
                        || o.col + o.width <= l.col));
                }
            }
        }
    }
    send(&mut s, '2');
    exchange(&mut s, "keys?page=0", 200, KEYS);
    send(&mut s, 'b');
    for c in "11111111".chars() {
        send(&mut s, c);
    }
    s.press(Input::Enter);
    exchange(&mut s, "keys/disable", 200, r#"{"status":"disabled"}"#);
    assert_eq!(s.api.keys()[0].status, "disabled");
    send(&mut s, 'x');
    assert!(matches!(s.modal, Modal::None));
    assert!(s.next_request().is_none());
    send(&mut s, 'b');
    assert!(matches!(s.modal, Modal::None));
}

#[test]
fn statement_details_preserve_exact_sub_micro_credit_without_automatic_refresh() {
    let mut s = screen();
    exchange(&mut s, "session", 200, SESSION);
    exchange(&mut s, "balance", 200, BALANCE);
    for _ in 0..3 {
        exchange(&mut s, "usage?", 200, USAGE);
    }
    let ledger = r#"{"entries":[{"at":1799999999999,"kind":"credit","reference":"ref","amount":"1","model":null,"input_tokens":null,"cached_input_tokens":null,"output_tokens":null,"status":"posted"}],"next_cursor":null}"#;
    exchange(&mut s, "ledger?", 200, ledger);
    s.press(Input::Enter);
    assert!(s
        .scene(18)
        .labels
        .iter()
        .any(|l| l.content.contains("0.000000001 USD")));
    s.clock.now.0 += 31_000;
    s.tick();
    assert!(!s.busy());
    s.press(Input::Enter);
    s.tick();
    assert!(s.busy());
}

#[test]
fn terminal_labels_hide_browser_actions() {
    let mut ctrl = Controller::terminal(Lang::Zh, screen().clock);
    let scene = ctrl.scene(18);
    assert!(scene.labels.iter().any(|l| l.content.contains("Ctrl+O")));
    assert!(scene.labels.iter().all(|l| !l.content.contains("浏览器")));
}

#[test]
fn terminal_never_sends_a_truncated_username() {
    let mut s = Controller::terminal(Lang::Zh, screen().clock);
    exchange(&mut s, "session", 401, "{}");
    s.paste(&"x".repeat(96));
    send(&mut s, 'a');
    s.press(Input::Tab);
    s.paste("example123456");
    s.press(Input::Enter);
    assert!(s.next_request().is_none());
    s.press(Input::Key(Key::Esc));
    assert_eq!(s.login.username, "");
}

#[test]
fn terminal_blur_discards_pending_issue_confirmation() {
    let mut ctrl = logged_in();
    ctrl.terminal = true;
    send(&mut ctrl, '2');
    exchange(&mut ctrl, "keys", 200, KEYS);
    send(&mut ctrl, 'n');
    assert!(matches!(ctrl.modal, Modal::Create));
    ctrl.hide_secret();
    ctrl.press(Input::Enter);
    assert!(matches!(ctrl.modal, Modal::None));
    assert!(ctrl.next_request().is_none());
}
