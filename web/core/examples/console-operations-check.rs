//! The parent pins two locally generated HTTPS origins. Use only with its private pipes.
#![forbid(unsafe_code)]

use burncloud_console::client::{
    operations::{Decision, Funding, Ops, Profile, Report, Transport},
    ops_view::Panel,
    Action, Client, Fault, Preference,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, IsTerminal, Write};

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Run {
    Standard(Credentials),
    Incident {
        admin: String,
        finance: String,
        incident: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    admin: String,
    finance: String,
    customer: String,
}

#[derive(Deserialize)]
struct Reply {
    status: u16,
    payload: String,
}

fn read<T: serde::de::DeserializeOwned>() -> Result<T, Fault> {
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| Fault::Protocol)?;
    serde_json::from_str(&line).map_err(|_| Fault::Protocol)
}
struct Pipe(&'static str);
impl Transport for Pipe {
    fn send(
        &mut self,
        method: &str,
        path: &str,
        csrf: &str,
        body: Option<&str>,
    ) -> Result<(u16, String), Fault> {
        let mut writer = io::stdout().lock();
        let msg = json!({"actor":self.0,"method":method,"path":path,"csrf":csrf,"body":body});
        writeln!(writer, "{msg}")
            .and_then(|()| writer.flush())
            .map_err(|_| Fault::Protocol)?;
        let r: Reply = read()?;
        Ok((r.status, r.payload))
    }
}
fn customer(c: &mut Client, action: Action) -> Result<(), Fault> {
    let req = c.request(action)?;
    let (status, reply) = Pipe("customer").send(
        req.method,
        &req.path,
        req.csrf.as_deref().ok_or(Fault::Protocol)?,
        req.body.as_deref(),
    )?;
    c.receive_for(req.id, status, &reply)
}
fn check(condition: bool) -> Result<(), Fault> {
    condition.then_some(()).ok_or(Fault::Protocol)
}
fn account(password: String) -> Result<Client, Fault> {
    let mut c = Client::default();
    customer(
        &mut c,
        Action::Register {
            username: "customer.fleet".into(),
            password,
        },
    )?;
    customer(&mut c, Action::Prices)?;
    check(c.prices().iter().any(|p| {
        p.model == "gpt-4o"
            && p.channel == "qiniu"
            && p.input == 2_500_000_000
            && p.cached_input == 1_250_000_000
            && p.output == 10_000_000_000
    }))?;
    customer(&mut c, Action::Preference)?;
    check(c.preference() == Some(Preference::Stable))?;
    for choice in [
        Preference::Cheapest,
        Preference::Quality,
        Preference::Stable,
    ] {
        customer(&mut c, Action::SetPreference(choice))?;
        customer(&mut c, Action::Preference)?;
        check(c.preference() == Some(choice))?;
    }
    customer(&mut c, Action::Issue)?;
    check(c.take_plaintext().is_some())?;
    customer(&mut c, Action::Keys(0))?;
    let [key] = c.keys() else {
        return Err(Fault::Protocol);
    };
    let disable = Action::Disable {
        key_id: key.key_id.clone(),
        prefix: key.prefix.clone(),
    };
    customer(&mut c, disable)?;
    customer(&mut c, Action::Keys(0))?;
    check(c.keys().first().is_some_and(|k| k.status == "disabled"))?;
    Ok(c)
}

fn send_panel(panel: &mut Panel, method: &str) -> Result<(), Fault> {
    dispatch(panel, "admin", method, 200)
}

fn dispatch(panel: &mut Panel, actor: &'static str, method: &str, code: u16) -> Result<(), Fault> {
    let op = panel.take().ok_or(Fault::Protocol)?;
    check(op.method == method)?;
    let (status, reply) = Pipe(actor).send(method, &op.path, &op.csrf, op.body.as_deref())?;
    check(status == code)?;
    panel.receive(op.id, Some((status, &reply)));
    Ok(())
}

fn confirm_fields(view: &mut Panel, reference: &str, target: &str) -> Result<(), Fault> {
    for field in [reference, target] {
        for c in field.chars() {
            view.key(&c.to_string());
        }
        if field == reference {
            view.key("Tab");
        }
    }
    check(!view.lines(78, 18).join(" ").contains(reference))?;
    view.key("Enter");
    Ok(())
}

fn panel_login(actor: &'static str, username: &str, password: &str) -> Result<Panel, Fault> {
    let mut panel = Panel::new();
    panel.paste(username);
    panel.key("Tab");
    panel.paste(password);
    panel.key("Enter");
    dispatch(&mut panel, actor, "POST", 200)?;
    dispatch(&mut panel, actor, "GET", 200)?;
    Ok(panel)
}

fn verify_incident(admin: &str, finance: &str, rid: &str) -> Result<(), Fault> {
    let direction = match rid {
        "panel-release" => "整笔释放",
        "panel-settle" => "补结 USD 6.000028750",
        _ => return Err(Fault::Protocol),
    };
    let reference = format!("proof-{rid}");
    let mut maker = panel_login("finance", "ops.finance", finance)?;
    let mut reviewer = panel_login("admin", "admin", admin)?;
    maker.key("5");
    dispatch(&mut maker, "finance", "GET", 200)?;
    maker.key("N");
    let proposal = maker.lines(78, 18).join(" ");
    check(proposal.contains(rid) && proposal.contains(direction))?;
    confirm_fields(&mut maker, &reference, rid)?;
    dispatch(&mut maker, "finance", "POST", 200)?;
    let receipt = maker.lines(78, 18).join(" ");
    let (_, details) = receipt.split_once("申请 #").ok_or(Fault::Protocol)?;
    let id = details.split_whitespace().next().ok_or(Fault::Protocol)?;
    check(details.contains("待审批") && !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))?;
    maker.key("6");
    dispatch(&mut maker, "finance", "GET", 200)?;
    maker.key("a");
    check(maker.take().is_none() && maker.lines(78, 18).join(" ").contains("不可复核本人申请"))?;
    for (action, preview, http, status) in [
        ("a", "确认", 503, "未确认"),
        ("u", "按原单恢复", 200, "原单已核实"),
    ] {
        reviewer.key("6");
        send_panel(&mut reviewer, "GET")?;
        reviewer.key(action);
        let form = reviewer.lines(78, 18).join(" ");
        check(
            form.contains(direction)
                && form.contains(preview)
                && form.contains(rid)
                && form.contains(&format!("#{id}"))
                && !form.contains(&reference),
        )?;
        confirm_fields(&mut reviewer, &reference, id)?;
        dispatch(&mut reviewer, "admin", "POST", http)?;
        check(reviewer.lines(78, 18).join(" ").contains(status) && reviewer.take().is_none())?;
    }
    reviewer.key("6");
    send_panel(&mut reviewer, "GET")?;
    check(
        reviewer
            .lines(78, 18)
            .join(" ")
            .contains(&format!("#{id}  已执行")),
    )?;
    for (actor, mut panel) in [("admin", reviewer), ("finance", maker)] {
        panel.hide();
        dispatch(&mut panel, actor, "DELETE", 200)?;
        check(panel.lines(78, 18).join(" ").contains("已退出"))?;
    }
    Ok(())
}

fn verify_decisions(
    view: &mut Panel,
    finance: &mut Ops<Pipe>,
    client: &mut Client,
) -> Result<(), Fault> {
    for (key, reference, preview, status, balance) in [
        ("d", "panel-test-deny", "驳回申请", "已驳回", 2_000_000_001),
        ("a", "panel-test-apply", "确认入账", "已入账", 2_000_000_002),
    ] {
        let account = client.account().ok_or(Fault::Protocol)?.to_owned();
        let id = finance.submit(&Funding::Credit {
            account: account.clone(),
            credit_id: reference.into(),
            amount: "0.000000001".into(),
        })?;
        view.key("6");
        send_panel(view, "GET")?;
        view.key(key);
        let screen = view.lines(78, 18).join(" ");
        check(
            screen.contains(preview)
                && screen.contains(&account)
                && screen.contains(&format!("#{id}"))
                && screen.contains("0.000000001")
                && !screen.contains(reference),
        )?;
        confirm_fields(view, reference, &id)?;
        send_panel(view, "POST")?;
        check(view.lines(78, 18).join(" ").contains(status))?;
        check(view.take().is_none())?;
        customer(client, Action::Balance)?;
        check(client.available() == Some(balance) && client.held() == Some(0))?;
    }
    Ok(())
}

fn inspect_panel(
    password: &str,
    finance: &mut Ops<Pipe>,
    client: &mut Client,
) -> Result<(), Fault> {
    let mut view = Panel::new();
    view.paste("admin");
    view.key("Tab");
    view.paste(password);
    check(!view.lines(100, 30).join(" ").contains(password))?;
    view.key("Enter");
    send_panel(&mut view, "POST")?;
    for key in ["", "2", "3", "4", "5", "6", "7", "8"] {
        if !key.is_empty() {
            view.key(key);
        }
        send_panel(&mut view, "GET")?;
        let rows = view.lines(100, 30).join(" ");
        let title = match key {
            "6" => "审批单",
            "5" => "异常单",
            _ => "只读",
        };
        check(rows.contains(title) && !rows.contains("响应不匹配") && !rows.contains(password))?;
    }
    verify_decisions(&mut view, finance, client)?;
    view.hide();
    send_panel(&mut view, "DELETE")?;
    check(view.lines(100, 30).join(" ").contains("已退出"))
}

fn main() -> Result<(), Fault> {
    check(!io::stdin().is_terminal() && !io::stdout().is_terminal())?;
    let credentials = match read::<Run>()? {
        Run::Standard(data) => data,
        Run::Incident {
            admin,
            finance,
            incident,
        } => return verify_incident(&admin, &finance, &incident),
    };
    let mut c = account(credentials.customer)?;
    let mut owner = Ops::login(Pipe("admin"), "admin", &credentials.admin)?;
    let staff = owner.operators()?;
    let named = staff
        .iter()
        .find(|o| o.username() == "ops.finance")
        .ok_or(Fault::Protocol)?;
    check(named.profile() == Profile::Finance)?;
    let auditor = owner.grant(named, Profile::Auditor)?;
    let mut audit = Ops::login(Pipe("finance"), "ops.finance", &credentials.finance)?;
    check(audit.report(Report::Health)?["wallet"] == true)?;
    check(matches!(audit.orders(0), Err(Fault::Forbidden)))?;
    owner.grant(&auditor, Profile::Finance)?;
    check(matches!(
        audit.report(Report::Health),
        Err(Fault::Unauthorized)
    ))?;
    let mut finance = Ops::login(Pipe("finance"), "ops.finance", &credentials.finance)?;
    for r in [
        Report::Accounts(0),
        Report::Keys(0),
        Report::Catalog(0),
        Report::Prices(0),
        Report::Ledger(0),
        Report::Audit(0),
        Report::Holds,
        Report::Waiting(0),
        Report::Health,
        Report::History(0),
        Report::Stats { days: 1, page: 0 },
    ] {
        owner.report(r)?;
    }
    for (reference, decision) in [("reject", Decision::Reject), ("confirm", Decision::Confirm)] {
        let request = Funding::Credit {
            account: c.account().ok_or(Fault::Protocol)?.into(),
            credit_id: reference.into(),
            amount: "2.000000001".into(),
        };
        let id = owner.submit(&request)?;
        let orders = finance.orders(0)?;
        let order = orders
            .approvals
            .iter()
            .find(|o| o.id() == id)
            .ok_or(Fault::Protocol)?;
        check(
            order.request() == &request
                && order.status() == "pending"
                && order.requester() == "ops_admin",
        )?;
        check(owner.decide(order, decision) == Err(Fault::Invalid))?;
        finance.decide(order, decision)?;
        check(finance.decide(order, decision) == Err(Fault::Invalid))?;
        customer(&mut c, Action::Balance)?;
        check(
            c.available()
                == Some(if decision == Decision::Confirm {
                    2_000_000_001
                } else {
                    0
                })
                && c.held() == Some(0),
        )?;
    }
    let catalog = owner.report(Report::Catalog(0))?;
    let revision = catalog["catalog"][0]["updated_at"]
        .as_i64()
        .ok_or(Fault::Protocol)?;
    let next = owner.set_listed("gpt-4o", "qiniu", revision, false)?;
    customer(&mut c, Action::Prices)?;
    check(c.prices().is_empty())?;
    owner.set_listed("gpt-4o", "qiniu", next, true)?;
    customer(&mut c, Action::Prices)?;
    check(c.prices().len() == 1)?;
    let account = c.account().ok_or(Fault::Protocol)?.to_owned();
    owner.logout()?;
    inspect_panel(&credentials.admin, &mut finance, &mut c)?;
    customer(&mut c, Action::Logout)?;
    finance.logout()?;
    let mut owner = Ops::login(Pipe("admin"), "admin", &credentials.admin)?;
    owner.set_enabled(&account, false)?;
    owner.set_enabled(&account, true)?;
    owner.logout()
}
