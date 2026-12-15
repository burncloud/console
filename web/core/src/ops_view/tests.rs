use super::{Call, Panel, BAD_REPLY, SESSION, UNCERTAIN};
use serde_json::{json, Value};

fn screen(p: &Panel) -> String {
    p.lines(100, 40).join(" ")
}

fn identity() -> Value {
    json!({"account":"ops_admin","username":"admin","role":"admin","csrf":"T".repeat(43)})
}

fn input(p: &mut Panel) {
    p.paste("AdMiN");
    p.key("Tab");
    p.paste("test-password!\r\n");
    assert!(!screen(p).contains("AdMiN"));
    assert!(!screen(p).contains("test-password"));
    p.key("Enter");
}

fn start() -> (Panel, Call) {
    let mut p = Panel::new();
    input(&mut p);
    let call = p.take().unwrap();
    assert_eq!(call.method, "POST");
    assert_eq!(call.path, SESSION);
    assert_eq!(call.csrf, "login");
    assert_eq!(
        serde_json::from_str::<Value>(call.body.as_ref().unwrap()).unwrap(),
        json!({"username":"admin","password":"test-password!"})
    );
    assert!(p.username.is_empty() && p.password.is_empty());
    assert!(p.take().is_none());
    (p, call)
}

fn opened() -> Panel {
    let (mut p, login) = start();
    p.receive(login.id, Some((200, &identity().to_string())));
    p
}

fn read(p: &mut Panel, path: &str) -> Call {
    let op = p.take().unwrap();
    assert_eq!(op.method, "GET");
    assert_eq!(op.path, format!("/ops/v1/{path}"));
    assert_eq!(op.csrf, "T".repeat(43));
    assert!(op.body.is_none());
    op
}

fn report(p: &mut Panel, key: &str, path: &str, data: &Value) -> String {
    p.key(key);
    let call = read(p, path);
    p.receive(call.id, Some((200, &data.to_string())));
    let result = screen(p);
    assert!(!result.contains(&"T".repeat(43)));
    result
}

fn stats() -> Value {
    json!({"more":false,"since":10,"until":86_400_010,
       "traffic":[{"model":"tiny","channel":"local","attempts":4,"succeeded":3,"excluded":1}],
       "revenue":[{"account":"alice","model":null,"channel":null,"charges":1,"charged":"9999999999999999","metered":0,"uncached":null,"cached":null,"output":null}]})
}

fn open() -> Panel {
    let mut p = opened();
    let result = report(&mut p, "", "stats?days=1&page=0", &stats());
    assert!(result.contains("3/4") && result.contains("9999999.999999999"));
    assert!(result.contains("输入 未知"));
    p
}

#[test]
fn strict_login_and_no_cookie_restoration_or_replay() {
    let mut p = Panel::new();
    assert!(p.take().is_none());
    p.paste("admin");
    p.key("Enter");
    for bad in [
        "p\nEnter\nabcd",
        "password\n\n",
        "1234\t67890",
        &"x".repeat(257),
    ] {
        p.paste(bad);
        p.key("Enter");
        assert!(p.take().is_none() && p.password.is_empty());
    }
    p.hide();
    input(&mut p);
    p.hide();
    assert!(p.take().is_none());
    for (field, value) in [
        ("username", "ops.other"),
        ("role", "customer"),
        ("account", "u_012"),
        ("csrf", "bad"),
        ("echo", "bad"),
    ] {
        let (mut p, login) = start();
        let mut wrong = identity();
        wrong[field] = json!(value);
        p.receive(login.id, Some((200, &wrong.to_string())));
        assert!(p.take().is_none() && p.csrf.is_empty());
    }
    let (mut p, login) = start();
    p.receive(login.id, None);
    p.receive(login.id, Some((200, &identity().to_string())));
    assert!(p.take().is_none() && p.csrf.is_empty());
}

#[test]
fn named_operators_can_switch_away_from_a_forbidden_dashboard() {
    let mut p = Panel::new();
    for c in "ops.support".chars() {
        p.key(&c.to_string());
    }
    p.key("Enter");
    p.paste("test-only-1\n");
    p.key("Enter");
    let id = p.take().unwrap().id;
    let mut named = identity();
    named["account"] = json!(format!("ops_{}", "c".repeat(32)));
    named["username"] = json!("ops.support");
    p.receive(id, Some((200, &named.to_string())));
    let op = read(&mut p, "stats?days=1&page=0");
    p.receive(op.id, Some((403, r#"{"error":"forbidden"}"#)));
    assert!(screen(&p).contains("权限"));
    let accounts = json!({"accounts":[{"account":"a","username":"sk-regression","created_at":1,"enabled":true,"available":"-1","held":"20","deposited":"1","account_pending":false}],"more":false});
    let result = report(&mut p, "Tab", "accounts?page=0", &accounts);
    assert!(!result.contains("sk-regression"));
    assert!(result.contains("[已隐藏]") && result.contains("-0.000000001"));
    p.key("r");
    assert!(!screen(&p).contains("-0.000000001"));
    let op = read(&mut p, "accounts?page=0");
    p.receive(op.id, Some((403, r#"{"error":"invalid_csrf"}"#)));
    assert_eq!(p.csrf, "");
}

#[test]
fn hidden_login_or_in_flight_read_can_only_trigger_logout() {
    let (mut p, op) = start();
    p.hide();
    p.hide();
    p.receive(op.id, Some((200, &identity().to_string())));
    p.hide();
    let close = p.take().unwrap();
    assert_eq!(close.method, "DELETE");
    assert_eq!(close.path, SESSION);
    assert_eq!(close.csrf, "T".repeat(43));
    assert_eq!(close.body.as_deref(), Some("{}"));
    p.receive(close.id, None);
    assert!(p.csrf.is_empty() && screen(&p).contains(UNCERTAIN));
    let mut p = opened();
    let old = read(&mut p, "stats?days=1&page=0");
    p.hide();
    let close = p.take().unwrap();
    p.receive(old.id, Some((200, &stats().to_string())));
    assert!(!screen(&p).contains("alice"));
    assert_eq!(close.method, "DELETE");
    p.receive(close.id, Some((200, r#"{"ok":true}"#)));
    assert!(screen(&p).contains("已退出") && p.take().is_none());
}

#[test]
fn stale_duplicate_wrong_and_lost_responses_never_repopulate_rows() {
    let mut p = opened();
    p.receive(p.serial, Some((200, &stats().to_string())));
    let op = read(&mut p, "stats?days=1&page=0");
    p.receive(op.id + 1, Some((200, &stats().to_string())));
    assert!(!screen(&p).contains("alice"));
    p.receive(op.id, Some((200, r#"{"accounts":[],"more":false}"#)));
    assert!(screen(&p).contains(BAD_REPLY));
    p.receive(op.id, Some((200, &stats().to_string())));
    assert!(!screen(&p).contains("alice"));
    p.key("Enter");
    let op = read(&mut p, "stats?days=1&page=0");
    p.receive(op.id, None);
    assert!(screen(&p).contains("超时") && p.take().is_none());
    p.key("Enter");
    let op = read(&mut p, "stats?days=1&page=0");
    p.receive(op.id, Some((401, "sensitive-error-body")));
    assert!(!screen(&p).contains("sensitive") && p.csrf.is_empty());
}

#[test]
fn pricing_fallback_catalog_and_paged_navigation() {
    let mut p = open();
    let listing = json!({"channel":"local","model":"tiny","status":"listed","priced":true,"updated_at":1,"max_output_tokens":1024});
    let result = report(
        &mut p,
        "3",
        "catalog?page=0",
        &json!({"catalog":vec![listing.clone();50],"more":true}),
    );
    assert!(result.contains("上架") && result.contains("1024"));
    let result = report(
        &mut p,
        "PageDown",
        "catalog?page=1",
        &json!({"catalog":[],"more":false}),
    );
    assert!(result.contains("暂无记录"));
    p.key("PageDown");
    assert!(p.take().is_none());
    report(
        &mut p,
        "PageUp",
        "catalog?page=0",
        &json!({"catalog":[listing],"more":false}),
    );
    let rate = json!({"id":"p","model":"tiny","channel":"local","price_in":"2","cached":"0","price_out":"3","pending":false,"currency":"USD","effective_at":5});
    let result = report(
        &mut p,
        "ArrowRight",
        "prices?page=0",
        &json!({"prices":[rate],"more":false}),
    );
    assert!(result.contains("0.000000002（沿用输入价）"));
    let first = screen(&p);
    p.key("ArrowDown");
    assert_ne!(screen(&p), first);
    p.key("ArrowUp");
    assert_eq!(screen(&p), first);
    for w in [0, 1, 7, 30, 77] {
        let lines = p.lines(w, 10);
        assert!(lines.len() <= 10);
        assert!(lines.iter().all(|s| s
            .chars()
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<u16>()
            <= w));
    }
}

#[test]
fn malformed_replies_cannot_inject_markup_or_credentials() {
    let mut p = open();
    for model in ["a\nlogout", "a\u{1b}[2J", &"T".repeat(43)] {
        let mut data = stats();
        data["traffic"][0]["model"] = json!(model);
        assert!(report(&mut p, "1", "stats?days=1&page=0", &data).contains(BAD_REPLY));
    }
    let mut data = stats();
    data["traffic"][0]["model"] = json!("<script>");
    let output = report(&mut p, "1", "stats?days=1&page=0", &data);
    assert!(output.contains("[已隐藏]") && !output.contains("<script>"));
    data["until"] = json!(100);
    assert!(report(&mut p, "1", "stats?days=1&page=0", &data).contains(BAD_REPLY));
    p.key("8");
    let op = read(&mut p, "health");
    p.receive(op.id, Some((200, &"x".repeat(1_048_577))));
    assert!(screen(&p).contains(BAD_REPLY));
}

#[test]
fn incident_waiting_order_and_health_have_no_mutating_shortcuts() {
    let mut p = open();
    let row = json!({"account":"alice","created_at":2,"request_id":"batch=3","held_nanos":"5","confirmed_nanos":"4"});
    let mut incident = row.clone();
    incident["request_id"] = json!("order#2026");
    incident["kind"] = json!("settle_unfinished");
    incident["hold_id"] = json!("volatile-identifier");
    let data = report(&mut p, "5", "holds", &json!({"holds":[incident]}));
    assert!(
        data.contains("结算中断")
            && data.contains("[已隐藏]")
            && !data.contains("volatile-identifier")
    );
    let mut order = json!({"id":"1","requester":"ops_admin","reviewer":null,"status":"pending","created_at":3,"reviewed_at":null,"request":{"action":"holds/release","kind":"usage_unreadable","account":"alice","amount_nanos":null,"reference":"private-ref","request_id":"r","hold_id":"h"}});
    let present = |p: &mut Panel, row: &Value| {
        report(
            p,
            "6",
            "approvals?page=0",
            &json!({"approvals":[row],"more":false}),
        )
    };
    let data = present(&mut p, &order);
    assert!(
        data.contains("待审批") && data.contains("释放 alice") && !data.contains("private-ref")
    );
    order["request"]["amount_nanos"] = json!("2");
    assert!(present(&mut p, &order).contains(BAD_REPLY));
    order["request"]["action"] = json!("holds/settle");
    assert!(present(&mut p, &order).contains("结算 alice"));
    order["request"] =
        json!({"action":"credits","amount":"1.23","credit_id":"c","account":"alice"});
    assert!(present(&mut p, &order).contains("入账 alice USD 1.23"));
    assert!(report(
        &mut p,
        "6",
        "approvals?page=0",
        &json!({"approvals":[order,order],"more":false})
    )
    .contains(BAD_REPLY));
    p.paste("confirm\n");
    for key in ["c", "y", "!", "/", "x", "approve", "Enter"] {
        p.key(key);
    }
    read(&mut p, "approvals?page=0");
    p.receive(p.serial, None);
    let data = report(
        &mut p,
        "7",
        "holds/waiting?page=0",
        &json!({"waiting":[row],"more":false}),
    );
    assert!(data.contains("已确认 0.000000004"));
    let data = report(
        &mut p,
        "8",
        "health",
        &json!({"wallet":true,"identity":false,"relay":true}),
    );
    assert!(data.contains("身份 异常"));
    p.key("Escape");
    assert_eq!(p.take().unwrap().method, "DELETE");
}

fn credit() -> Value {
    json!({"id":"29","requester":format!("ops_{}", "e".repeat(32)),"reviewer":null,
        "status":"pending","created_at":3,"reviewed_at":null,
        "request":{"action":"credits","account":format!("u_{}", "b".repeat(32)),
            "amount":"0.000000001","credit_id":"q/bc:Test-7"}})
}

fn approval_page(p: &mut Panel, orders: &[Value]) -> String {
    report(
        p,
        "6",
        "approvals?page=0",
        &json!({"approvals":orders,"more":false}),
    )
}

fn keyboard(p: &mut Panel, text: &str) {
    for ch in text.chars() {
        p.key(&ch.to_string());
    }
}

fn type_credit(p: &mut Panel, reference: &str, id: &str) {
    keyboard(p, reference);
    p.key("Tab");
    keyboard(p, id);
    assert!(!screen(p).contains(reference));
    p.key("Enter");
}

fn review(p: &mut Panel, action: &str) {
    let mut earlier = credit();
    earlier["id"] = json!("31");
    earlier["request"]["credit_id"] = json!("elsewhere");
    approval_page(p, &[earlier, credit()]);
    p.key("ArrowDown");
    p.key(action);
    let preview = p.lines(78, 18).join(" ");
    for field in [
        "#29",
        "0.000000001",
        &"b".repeat(32),
        &"e".repeat(32),
        if action == "a" {
            "确认入账"
        } else {
            "驳回申请"
        },
    ] {
        assert!(preview.contains(field));
    }
    assert!(!preview.contains("#31"));
    assert!(!preview.contains("q/bc:Test-7"));
    assert!(p.take().is_none());
}

#[test]
fn credit_review_binds_exact_snapshot_and_makes_one_decision() {
    for (key, verb, status, message) in [
        ("a", "confirm", "applied", "已入账"),
        ("d", "reject", "rejected", "已驳回"),
    ] {
        let mut p = open();
        review(&mut p, key);
        type_credit(&mut p, "q/bc:Test-7", "29");
        let call = p.take().unwrap();
        assert_eq!(call.method, "POST");
        assert_eq!(call.csrf, "T".repeat(43));
        assert_eq!(call.path, format!("/ops/v1/approvals/{verb}"));
        assert_eq!(call.body.as_deref(), Some(r#"{"id":"29"}"#));
        p.key("Enter");
        assert!(p.take().is_none());
        let ok = json!({"id":"29","status":status}).to_string();
        p.receive(call.id, Some((200, &ok)));
        assert!(screen(&p).contains(message));
        p.key(key);
        assert!(!screen(&p).contains("凭据编号"));
        assert!(p.take().is_none());
    }
}

#[test]
fn credit_review_rejects_self_ineligible_rows_and_invalid_credentials() {
    let mut p = open();
    for (field, value) in [
        ("requester", json!("ops_admin")),
        ("status", json!("uncertain")),
        ("account", json!("sk-abc")),
        ("amount", json!("0")),
        ("credit_id", json!("invalid?ref")),
    ] {
        let mut item = credit();
        if matches!(field, "requester" | "status") {
            item[field] = value;
            if field == "status" {
                item["reviewer"] = json!("ops_admin");
                item["reviewed_at"] = json!(5);
            }
        } else {
            item["request"][field] = value;
        }
        approval_page(&mut p, &[item]);
        for key in ["a", "d"] {
            p.key(key);
            assert!(!screen(&p).contains("凭据编号"));
            assert!(p.take().is_none());
        }
    }
    for (reference, id) in [
        ("another", "29"),
        ("q/bc:Test-7é", "29"),
        ("q/bc:Test-7", "31"),
        ("q/bc:Test-7", "029"),
    ] {
        review(&mut p, "a");
        type_credit(&mut p, reference, id);
        assert!(p.take().is_none());
        p.key("Escape");
        assert!(p.take().is_none());
    }
    review(&mut p, "d");
    p.paste("q/bc:Test-7");
    p.key("Tab");
    p.paste("29");
    p.key("Enter");
    assert!(p.take().is_none());
    p.key("Escape");
    p.key("r");
    read(&mut p, "approvals?page=0");
}

#[test]
fn credit_review_never_retries_on_timeout_rejection_or_wrong_receipt() {
    for reply in [
        None,
        Some((409, "")),
        Some((503, "")),
        Some((403, "")),
        Some((200, r#"{"id":"31","status":"applied"}"#)),
        Some((200, r#"{"id":"29","status":"rejected"}"#)),
        Some((200, r#"{"id":"29","status":"applied","extra":true}"#)),
    ] {
        let mut p = open();
        review(&mut p, "a");
        type_credit(&mut p, "q/bc:Test-7", "29");
        let call = p.take().unwrap();
        p.receive(call.id, reply);
        p.receive(call.id, Some((200, r#"{"id":"29","status":"applied"}"#)));
        assert!(!screen(&p).contains("已入账"));
        assert!(screen(&p).contains("核对"));
        p.key("a");
        assert!(!screen(&p).contains("凭据编号"));
        assert!(p.take().is_none());
    }
}

#[test]
fn credit_review_locks_during_entry_before_send_and_after_dispatch() {
    for step in 0..=2 {
        let mut p = open();
        review(&mut p, "a");
        if step > 0 {
            type_credit(&mut p, "q/bc:Test-7", "29");
        }
        let sent = (step == 2).then(|| p.take().unwrap());
        p.hide();
        assert!(!screen(&p).contains("0.000000001"));
        if let Some(post) = sent {
            p.receive(post.id, Some((200, r#"{"id":"29","status":"applied"}"#)));
        }
        let logout = p.take().unwrap();
        assert_eq!(logout.method, "DELETE");
        p.receive(logout.id, Some((200, r#"{"ok":true}"#)));
        assert!(!screen(&p).contains("已入账"));
        if step == 2 {
            assert!(screen(&p).contains("核对"));
        }
    }
}

#[test]
fn delayed_idle_timer_cannot_allow_credit_or_renew_by_paste() {
    let mut p = open();
    review(&mut p, "a");
    keyboard(&mut p, "q/bc:Test-7");
    p.key("Tab");
    keyboard(&mut p, "29");
    let mut last = 2000.;
    p.input(super::Input::Paste("ignored"), &mut last, 901_999.);
    assert_eq!(last.to_bits(), 2000_f64.to_bits());
    p.input(super::Input::Key("Enter"), &mut last, 902_000.);
    assert_eq!(p.take().unwrap().method, "DELETE");
    assert!(!screen(&p).contains("0.000000001"));
    let mut p = open();
    p.input(super::Input::Paste("ignored"), &mut last, 1.);
    assert_eq!(p.take().unwrap().method, "DELETE");
    let mut p = Panel::new();
    let mut last = 0.;
    p.input(super::Input::Paste("admin"), &mut last, 899_999.);
    p.input(super::Input::Key("Tab"), &mut last, 900_000.);
    p.input(super::Input::Paste("test-password!"), &mut last, 900_001.);
    p.input(super::Input::Key("Enter"), &mut last, 900_002.);
    assert_eq!(p.take().unwrap().method, "POST");
}

fn hold_order(settle: bool, uncertain: bool) -> Value {
    let mut order = credit();
    order["request"] = json!({
        "action": if settle {"holds/settle"} else {"holds/release"},
        "account":format!("u_{}", "b".repeat(32)),
        "kind": if settle {"settle_unfinished"} else {"release_unfinished"},
        "reference":"proof-hidden",
        "request_id":"customer-request-1",
        "hold_id":"hidden-opaque-token",
        "amount_nanos": settle.then_some("6000028750")
    });
    if uncertain {
        order["status"] = json!("uncertain");
        order["reviewer"] = json!("ops_admin");
        order["reviewed_at"] = json!(10);
    }
    order
}

#[test]
fn hold_review_sends_only_original_number_and_checks_direction() {
    for settle in [false, true] {
        for (key, verb, status, result) in [
            (
                "a",
                "confirm",
                "applied",
                if settle { "已补结" } else { "已释放" },
            ),
            ("d", "reject", "rejected", "已驳回"),
            ("u", "recover", "applied", "原单已核实"),
        ] {
            let mut p = open();
            approval_page(&mut p, &[hold_order(settle, key == "u")]);
            for wrong in if key == "u" {
                vec!["a", "d"]
            } else {
                vec!["u"]
            } {
                p.key(wrong);
                assert!(!screen(&p).contains("凭据编号"));
            }
            p.key(key);
            let preview = p.lines(78, 18).join(" ");
            assert!(preview.contains("customer-request-1"));
            assert!(preview.contains(if settle {
                "6.000028750"
            } else {
                "整笔释放"
            }));
            assert!(!preview.contains("hidden-opaque-token") && !preview.contains("proof-hidden"));
            assert!(key != "u" || preview.contains("可能执行"));
            type_credit(&mut p, "proof-hidden", "29");
            let op = p.take().unwrap();
            assert_eq!(op.path, format!("/ops/v1/approvals/{verb}"));
            assert_eq!(op.body.as_deref(), Some(r#"{"id":"29"}"#));
            p.receive(
                op.id,
                Some((200, &json!({"id":"29","status":status}).to_string())),
            );
            assert!(screen(&p).contains(result));
            p.key(key);
            assert!(!screen(&p).contains("凭据编号") && p.take().is_none());
        }
    }
}

#[test]
fn hold_review_never_recovers_without_fresh_snapshot() {
    let mut p = open();
    let mut order = hold_order(true, true);
    approval_page(&mut p, &[order.clone()]);
    p.key("u");
    type_credit(&mut p, "proof-hidden", "29");
    let op = p.take().unwrap();
    p.receive(op.id, None);
    p.receive(op.id, Some((200, r#"{"id":"29","status":"applied"}"#)));
    assert!(screen(&p).contains("未确认"));
    p.key("u");
    assert!(!screen(&p).contains("凭据编号") && p.take().is_none());
    order["requester"] = json!("ops_admin");
    order["reviewer"] = json!(format!("ops_{}", "e".repeat(32)));
    approval_page(&mut p, &[order]);
    p.key("u");
    assert!(!screen(&p).contains("凭据编号") && p.take().is_none());
}

#[test]
fn hold_review_never_derives_amount_or_action_from_unsupported_orders() {
    let mut p = open();
    for (field, value) in [
        ("amount_nanos", json!("9223372036854775808")),
        ("kind", json!("usage_unreadable")),
        ("reference", json!("illegal?reference")),
        ("reference", json!("customer-request-1")),
        ("reference", json!("hidden-opaque-token")),
        ("reference", json!("Sk-private")),
        ("hold_id", json!("")),
        ("request_id", json!("sk-hidden")),
        ("request_id", json!("bad\nname")),
        ("account", json!("not-canonical")),
    ] {
        for key in ["a", "u"] {
            let mut item = hold_order(true, key == "u");
            item["request"][field] = value.clone();
            approval_page(&mut p, &[item]);
            p.key(key);
            assert!(!screen(&p).contains("凭据编号") && p.take().is_none());
        }
    }
}

#[test]
fn hold_review_reconciles_credit_explicitly_after_lost_ack() {
    let mut p = open();
    let mut order = credit();
    order["status"] = json!("uncertain");
    order["reviewer"] = json!("ops_admin");
    order["reviewed_at"] = json!(10);
    approval_page(&mut p, &[order]);
    p.key("u");
    assert!(screen(&p).contains("可能执行"));
    type_credit(&mut p, "q/bc:Test-7", "29");
    let op = p.take().unwrap();
    assert_eq!(op.path, "/ops/v1/approvals/recover");
    p.receive(op.id, Some((200, r#"{"id":"32","status":"applied"}"#)));
    assert!(screen(&p).contains("未确认"));
}

fn incident(settle: bool) -> Value {
    let fields = hold_order(settle, false)["request"].clone();
    json!({"account":fields["account"],"request_id":fields["request_id"],"kind":fields["kind"],
        "hold_id":fields["hold_id"],"held_nanos":"250000000", "created_at":42,
        "confirmed_nanos":fields["amount_nanos"]})
}

fn proposal(p: &mut Panel, item: &Value) {
    let mut unknown = incident(false);
    unknown["kind"] = json!("usage_unreadable");
    unknown["request_id"] = json!("previous");
    unknown["hold_id"] = json!("opaque-other");
    let list = report(p, "5", "holds", &json!({"holds":[unknown,item]}));
    assert!(list.contains("N 申请") && !list.contains("hidden-opaque-token"));
    p.key("n");
    assert!(!screen(p).contains("凭据编号"));
    p.key("ArrowDown");
    p.key("N");
    let preview = p.lines(78, 18).join(" ");
    for text in [
        "凭据编号",
        "客户",
        "customer-request-1",
        "0.250000000",
        "ops_admin",
        &"b".repeat(32),
    ] {
        assert!(preview.contains(text));
    }
    assert!(!preview.contains("hidden-opaque-token") && !preview.contains("previous"));
    assert!(p.take().is_none());
}

#[test]
fn hold_submit_requires_request_match_and_sends_exact_fixed_snapshot_once() {
    for settle in [false, true] {
        let mut p = open();
        proposal(&mut p, &incident(settle));
        assert!(screen(&p).contains(if settle {
            "补结 USD 6.000028750"
        } else {
            "整笔释放"
        }));
        type_credit(&mut p, "proof-hidden", "customer-request-2");
        assert!(p.take().is_none());
        p.paste("proof-hidden");
        p.key("Tab");
        keyboard(&mut p, "customer-request-1");
        p.key("Enter");
        assert!(p.take().is_none());
        type_credit(&mut p, "proof-hidden", "customer-request-1");
        let op = p.take().unwrap();
        assert_eq!(
            (op.method, op.path.as_str()),
            ("POST", "/ops/v1/approvals/request")
        );
        assert_eq!(op.csrf, "T".repeat(43));
        assert_eq!(
            serde_json::from_str::<Value>(&op.body.unwrap()).unwrap(),
            hold_order(settle, false)["request"]
        );
        p.key("Enter");
        assert!(p.take().is_none());
        p.receive(op.id, Some((200, r#"{"id":"39","status":"pending"}"#)));
        let lines = screen(&p);
        assert!(
            lines.contains("#39")
                && lines.contains("待审批")
                && !lines.contains("已释放")
                && !lines.contains("已补结")
        );
        p.key("n");
        assert!(p.take().is_none() && !screen(&p).contains("凭据编号"));
        p.key("6");
        assert!(!screen(&p).contains("#39"));
    }
}

#[test]
fn hold_submit_rejects_ambiguous_and_untrusted_snapshots() {
    let mut p = open();
    for (field, value) in [
        ("confirmed_nanos", json!("9223372036854775808")),
        ("confirmed_nanos", Value::Null),
        ("kind", json!("release_unfinished")),
        ("held_nanos", json!("-2")),
        ("request_id", json!("sk-sensitive")),
        ("hold_id", json!("customer-request-1")),
        ("account", json!("unknown")),
    ] {
        let mut item = incident(true);
        item[field] = value;
        report(&mut p, "5", "holds", &json!({"holds":[item]}));
        p.key("N");
        assert!(p.take().is_none() && !screen(&p).contains("凭据编号"));
    }
    let dup = report(
        &mut p,
        "5",
        "holds",
        &json!({"holds":[incident(true),incident(false)]}),
    );
    assert!(dup.contains(BAD_REPLY));
    p.key("n");
    assert!(p.take().is_none() && !screen(&p).contains("凭据编号"));
}

#[test]
fn hold_submit_rejects_stale_malformed_or_lost_receipts() {
    for answer in [
        None,
        Some((409, "{}")),
        Some((200, r#"{"id":"42","status":"applied"}"#)),
        Some((200, r#"{"id":"01","status":"pending"}"#)),
        Some((200, r#"{"id":"9223372036854775808","status":"pending"}"#)),
    ] {
        let mut p = open();
        proposal(&mut p, &incident(false));
        type_credit(&mut p, "proof-hidden", "customer-request-1");
        let op = p.take().unwrap();
        p.receive(op.id, answer);
        p.receive(op.id, Some((200, r#"{"id":"55","status":"pending"}"#)));
        p.key("n");
        assert!(screen(&p).contains("未确认") && !screen(&p).contains("#55"));
        assert!(p.take().is_none() && !screen(&p).contains("凭据编号"));
    }
}

#[test]
fn hold_submit_clears_pending_data_before_dispatch_on_idle_or_hide() {
    for hidden in [false, true] {
        let mut p = open();
        proposal(&mut p, &incident(false));
        keyboard(&mut p, "proof-hidden");
        p.key("Tab");
        keyboard(&mut p, "customer-request-1");
        if hidden {
            p.hide();
        } else {
            let mut last = 0.;
            p.input(super::Input::Key("Enter"), &mut last, super::IDLE_MILLIS);
        }
        assert_eq!(p.take().unwrap().method, "DELETE");
        assert!(!screen(&p).contains("customer-request-1") && !screen(&p).contains("凭据编号"));
    }
}

#[test]
fn hold_submit_zero_settlement_remains_distinct_from_release() {
    let mut p = open();
    let mut order = incident(true);
    order["confirmed_nanos"] = json!("0");
    proposal(&mut p, &order);
    assert!(screen(&p).contains("补结 USD 0.000000000"));
    for invalid in [
        "customer-request-1",
        "sk-secret",
        "hidden-opaque-token",
        &"T".repeat(43),
    ] {
        keyboard(&mut p, invalid);
        p.key("Tab");
        keyboard(&mut p, "customer-request-1");
        p.key("Enter");
        assert!(p.take().is_none());
    }
    type_credit(&mut p, "proof-hidden", "customer-request-1");
    let op = p.take().unwrap();
    let data = serde_json::from_str::<Value>(&op.body.unwrap()).unwrap();
    assert_eq!(data["amount_nanos"], "0");
    assert_eq!(data["action"], "holds/settle");
    p.receive(op.id, Some((403, "{}")));
    assert!(screen(&p).contains("授权已失效") && !screen(&p).contains("customer-request-1"));
}

#[test]
fn mixed_owners_keep_scrolled_case_and_confirmation_aligned() {
    let mut p = open();
    let mut items = Vec::new();
    for i in 1..=3 {
        let mut row = incident(false);
        row["request_id"] = json!(format!("customer-request-{i}"));
        row["hold_id"] = json!(format!("hidden-opaque-token-{i}"));
        if i < 3 {
            row["owner"] = json!("ops_admin");
        }
        items.push(row);
    }
    let shown = report(&mut p, "5", "holds", &json!({"holds":items}));
    assert!(shown.contains("责任人 ops_admin"));
    p.key("ArrowDown");
    p.key("ArrowDown");
    let third = p.lines(160, 22).join(" ");
    assert!(
        third.contains("customer-request-3")
            && third.contains("未分派")
            && !third.contains("customer-request-2")
    );
    p.key("N");
    let preview = p.lines(160, 22).join(" ");
    assert!(
        preview.contains("凭据编号")
            && preview.contains("customer-request-3")
            && !preview.contains("customer-request-2")
    );
    assert!(p.take().is_none());
}
