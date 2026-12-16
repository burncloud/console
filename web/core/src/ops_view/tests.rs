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
