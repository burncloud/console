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
