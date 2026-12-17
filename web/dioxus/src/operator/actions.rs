//! Mutations have an immutable target, an explicit review step and no automatic retry.
use super::{failure, fetch, fields, local, send, Panel, Region, Request};
use dioxus::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Choice {
    op: &'static str,
    en: &'static str,
    zh: &'static str,
}

fn choices(s: &Panel, row: &Value) -> Vec<Choice> {
    let owner = s.profile == "owner";
    let finance = owner || s.profile == "finance";
    let support = owner || s.profile == "support";
    let catalog = owner || s.profile == "catalog";
    let mut list = Vec::new();
    let mut add = |op, en, zh| list.push(Choice { op, en, zh });
    match s.selected {
        "accounts" if row["account"].is_string() => {
            if support && row["enabled"].is_boolean() {
                if row["enabled"] == true {
                    add("disable", "Block sign-in", "禁止登录");
                } else {
                    add("enable", "Enable sign-in", "允许登录");
                }
            }
            if finance && row["account_pending"] == false {
                add("credits", "Request credit", "发起入账审批");
            }
        }
        "keys" if support && row["key_id"].is_string() => {
            if row["status"] == "active" {
                add("keys/limits", "Edit limits", "编辑限额");
                add("keys/disable", "Disable key", "停用密钥");
                add("keys/revoke", "Revoke key", "撤销密钥");
            }
        }
        "operators"
            if owner
                && row["account"] != s.account
                && row["profile"] != "owner"
                && row["revision"].is_i64() =>
        {
            add("operators/profile", "Change role", "变更角色");
        }
        "catalog" if catalog && row["updated_at"].is_i64() => {
            if row["status"] == "listed" {
                add("delisted", "Delist model", "下架模型");
            } else if row["priced"] == true && row["status"] == "delisted" {
                add("listed", "List model", "上架模型");
            }
        }
        // Require the actual candidate with model, channel and prices. An ID alone cannot be reviewed.
        "prices" if catalog && row["pending"] == true && row["id"].is_string() => {
            add("price-reviews/confirm", "Approve new price", "批准新价格");
            add("price-reviews/reject", "Reject new price", "拒绝新价格");
        }
        "holds" if finance && row["owner"].is_null() && row["hold_id"].is_string() => {
            if row["kind"] == "usage_unreadable" || row["kind"] == "settle_unfinished" {
                add("holds/settle", "Request settlement", "发起结算审批");
            }
            if row["kind"] == "usage_unreadable" || row["kind"] == "release_unfinished" {
                add("holds/release", "Request release", "发起解冻审批");
            }
        }
        "approvals"
            if finance
                && row["requester"].is_string()
                && row["requester"] != s.account
                && row["request"].is_object() =>
        {
            if row["status"] == "pending" {
                add("approvals/confirm", "Approve", "批准");
                add("approvals/reject", "Reject", "驳回");
            } else if row["status"] == "uncertain" {
                add("approvals/recover", "Reconcile", "核对并恢复");
            }
        }
        _ => {}
    }
    list
}
const ROLES: &[&str] = &["finance", "support", "catalog", "auditor", "disabled"];
const PERIODS: &[&str] = &["daily", "monthly", "lifetime"];
type Inputs = BTreeMap<&'static str, String>;
pub(super) struct Draft {
    choice: Choice,
    row: Value,
    input: Inputs,
    review: Option<Value>,
}

fn dollars(value: &Value) -> Option<String> {
    let n = value.as_str()?.parse::<u64>().ok()?;
    Some(
        crate::catalog::dollars(n)
            .trim_start_matches('$')
            .to_owned(),
    )
}
fn usd(s: &str) -> Option<u64> {
    let (whole, frac) = match s.split_once('.') {
        Some((_, "")) => return None,
        Some(v) => v,
        None => (s, ""),
    };
    if whole.is_empty()
        || whole.len() > 10
        || frac.len() > 9
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|x| x.is_ascii_digit())
    {
        return None;
    }
    format!("{whole}{frac:0<9}")
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && i64::try_from(*n).is_ok())
}
fn reference(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:/".contains(&b)))
    .then_some(s)
}
impl Draft {
    fn new(choice: Choice, row: Value) -> Self {
        let mut input = Inputs::new();
        if choice.op == "keys/limits" {
            if let Some(n) = row["rpm"].as_u64() {
                input.insert("rpm", n.to_string());
            }
            if let Some(amount) = dollars(&row["spend"]) {
                input.insert("amount", amount);
            }
            if let Some(period) = row["period"].as_str() {
                input.insert("period", period.to_owned());
            }
        }
        Self {
            choice,
            row,
            input,
            review: None,
        }
    }
    fn get(&self, key: &str) -> &str {
        self.input.get(key).map_or("", String::as_str)
    }
    fn route(&self) -> &'static str {
        match self.choice.op {
            "credits" | "holds/settle" | "holds/release" => "approvals/request",
            "enable" | "disable" => "accounts/status",
            "listed" | "delisted" => "catalog",
            other => other,
        }
    }
    fn data(&self) -> Option<Value> {
        let row = &self.row;
        let op = self.choice.op;
        let amount = self.get("amount");
        let account = &row["account"];
        let key = &row["key_id"];
        let id = &row["id"];
        Some(match op {
            "enable" | "disable" => json!({"account":account,"enabled":op=="enable"}),
            "listed" | "delisted" => {
                json!({"model":row["model"],"channel":row["channel"],"status":op,"updated_at":row["updated_at"]})
            }
            "operators/profile" => {
                let role = self.get("profile");
                if !ROLES.contains(&role) || row["profile"] == role {
                    return None;
                }
                json!({"account":account,"profile":role,"revision":row["revision"]})
            }
            "keys/disable" | "keys/revoke" => json!({"account":account,"key_id":key}),
            "keys/limits" => {
                let rpm = match self.get("rpm") {
                    "" => None,
                    v => Some(v.parse::<u32>().ok().filter(|v| *v > 0)?),
                };
                let period = self.get("period");
                let spend = if period.is_empty() && amount.is_empty() {
                    None
                } else {
                    if !PERIODS.contains(&period) {
                        return None;
                    }
                    usd(amount)?;
                    Some(amount)
                };
                json!({"account":account,"key_id":key,"rpm":rpm,"amount":spend,"period":spend.map(|_|period)})
            }
            "credits" => {
                usd(amount)?;
                json!({"action":"credits","account":account,"amount":amount,"credit_id":reference(self.get("reference"))?})
            }
            "holds/settle" | "holds/release" => {
                let nanos = if op == "holds/release" {
                    None
                } else if row["kind"] == "settle_unfinished" {
                    Some(
                        row["confirmed_nanos"]
                            .as_str()?
                            .parse::<u64>()
                            .ok()?
                            .to_string(),
                    )
                } else {
                    Some(usd(amount)?.to_string())
                };
                json!({"action":op,"account":account,"request_id":row["request_id"],"hold_id":row["hold_id"],"kind":row["kind"],"amount_nanos":nanos,"reference":reference(self.get("reference"))?})
            }
            "price-reviews/confirm"
            | "price-reviews/reject"
            | "approvals/confirm"
            | "approvals/reject"
            | "approvals/recover" => json!({"id":id.as_str()?}),
            _ => return None,
        })
    }
}

pub(super) fn buttons(mut st: Signal<Panel>, r: Region, row: &Value) -> Element {
    let state = st.read();
    let options = choices(&state, row);
    if options.is_empty() {
        return rsx! {};
    }
    rsx! {div{class:"actions",for choice in options {
        button{class:"outline","data-op":choice.op,disabled:state.busy,
            onclick:{
                let target=row.clone();
                move |_|{
                    let mut live=st.write();
                    if live.busy{return;}
                    live.status=0;
                    live.receipt=Value::Null;
                    live.pending=Some(Draft::new(choice,target.clone()));
                }
            },{local(r,choice.en,choice.zh)}
        }
    }}}
}
fn set(mut st: Signal<Panel>, key: &'static str, v: String) {
    let mut state = st.write();
    if state.busy {
        return;
    }
    if let Some(d) = state.pending.as_mut() {
        d.review = None;
        d.input.insert(key, v);
        state.status = 0;
    }
}
fn review(mut st: Signal<Panel>) {
    let mut s = st.write();
    if !s.busy {
        if let Some(d) = s.pending.as_mut() {
            d.review = d.data();
            s.status = if d.review.is_none() { 422 } else { 0 };
        }
    }
}
fn commit(mut st: Signal<Panel>) {
    let request = {
        let mut s = st.write();
        if s.busy {
            return;
        }
        let Some(d) = s.pending.as_ref() else {
            return;
        };
        let Some(payload) = d.review.as_ref() else {
            return;
        };
        if d.data().as_ref() != Some(payload)
            || !choices(&s, &d.row).iter().any(|c| c.op == d.choice.op)
        {
            return;
        }
        let req = Request {
            id: 0,
            method: "POST",
            path: format!("/ops/v1/{}", d.route()),
            csrf: Some(s.csrf.clone()),
            body: Some(payload.to_string()),
        };
        s.busy = true;
        s.pending = None;
        s.reply = Value::Null;
        req
    };
    spawn(async move {
        match send(request).await {
            Ok(value) => {
                st.write().receipt = value;
                fetch(st).await;
            }
            Err(code) => failure(st, code),
        }
    });
}
fn input(st: Signal<Panel>, d: &Draft, key: &'static str, title: &str) -> Element {
    rsx! {label{style:"display:grid;gap:.35em","{title}"
        input{dir:"ltr",name:key,style:"max-width:100%",maxlength:96,autocomplete:"off",value:d.get(key),oninput:move|e|set(st,key,e.value())}
    }}
}
fn select(
    st: Signal<Panel>,
    d: &Draft,
    key: &'static str,
    options: &'static [&'static str],
) -> Element {
    rsx! {label{"{key} " select{name:key,value:d.get(key),onchange:move|e|set(st,key,e.value()),
        option{value:"","—"}for &v in options {option{value:v,"{v}"}}
    }}}
}
pub(super) fn edit(mut st: Signal<Panel>, r: Region, d: &Draft) -> Element {
    let w = r.w;
    let op = d.choice.op;
    let title = local(r, d.choice.en, d.choice.zh);
    let needs_amount = op == "keys/limits"
        || op == "credits"
        || (op == "holds/settle" && d.row["kind"] == "usage_unreadable");
    rsx! {div{id:"ops-edit",style:"display:grid;gap:1.1rem",
        h2{"{title}"}
        {fields(&d.row)}
        if d.row["request"].is_object(){{fields(&d.row["request"])}}
        if d.route()=="approvals/request"{p{{local(r,"A different operator must review this request.","提交后需另一名运营人员审批。")}}}
        if op=="approvals/recover"{p{{local(r,"Verify the original receipt and ledger before reconciling this order.","恢复前须核对原始凭据和账本。")}}}
        if let Some(payload)=d.review.as_ref(){
            h3{{local(r,"Check the change","核对变更")}}
            {fields(payload)}
            div{class:"actions",
                button{id:"ops-confirm",class:"primary",onclick:move|_|commit(st),"{w.confirm} · {title}"}
                button{class:"outline",onclick:move|_|st.write().pending=None,"{w.close}"}
            }
        }else{
            if op=="operators/profile"{{select(st,d,"profile",ROLES)}}
            if op=="keys/limits"{
                p{{local(r,"Blank RPM removes the request limit. Leave both period and USD blank to remove the spend limit.","RPM 留空会取消请求限额。周期和金额同时留空会取消消费限额。")}}
                {input(st,d,"rpm","RPM")}
                {select(st,d,"period",PERIODS)}
            }
            if needs_amount{{input(st,d,"amount",local(r,"Amount in USD","金额（美元）"))}}
            if d.route()=="approvals/request"{{input(st,d,"reference",local(r,"Unique receipt reference","唯一凭据编号"))}}
            div{class:"actions",
                button{id:"ops-review",class:"primary",onclick:move|_|review(st),{local(r,"Review change","核对变更")}}
                button{class:"outline",onclick:move|_|st.write().pending=None,"{w.close}"}
            }
        }
    }}
}
#[cfg(test)]
mod tests {
    use super::*;
    fn options(role: &str, tab: &'static str, row: &Value) -> Vec<Choice> {
        choices(
            &Panel {
                selected: tab,
                account: "me".into(),
                profile: role.into(),
                ..Panel::default()
            },
            row,
        )
    }
    #[test]
    fn approval_requires_another_operator() {
        let mut row =
            json!({"id":"42","requester":"me","request":{"action":"credits"},"status":"pending"});
        assert!(options("owner", "approvals", &row).is_empty());
        row["requester"] = json!("other");
        assert!(options("support", "approvals", &row).is_empty());
        let choices = options("finance", "approvals", &row);
        assert_eq!(choices.len(), 2);
        let d = Draft::new(choices[0], row);
        assert_eq!(d.route(), "approvals/confirm");
        assert_eq!(d.data(), Some(json!({"id":"42"})));
    }
    #[test]
    fn no_direct_credit_and_no_rounding() {
        let row = json!({"account":"customer","account_pending":false});
        let mut d = Draft::new(options("finance", "accounts", &row)[0], row);
        assert_eq!(d.route(), "approvals/request");
        d.input.insert("reference", "receipt-1".into());
        for bad in ["", "1e4", "-1", "1.0000000001", "0", "9223372036.854775808"] {
            d.input.insert("amount", bad.into());
            assert!(d.data().is_none());
        }
        d.input.insert("amount", "0.000000001".into());
        assert_eq!(
            d.data(),
            Some(
                json!({"action":"credits","amount":"0.000000001","credit_id":"receipt-1","account":"customer"})
            )
        );
    }
    #[test]
    fn limits_roundtrip_and_confirmed_holds_are_locked() {
        let key = json!({"key_id":"id","account":"a","status":"active","spend":"5000000001","period":"daily","rpm":90});
        assert!(options("auditor", "keys", &key).is_empty());
        let disabled = json!({"key_id":"id","status":"disabled"});
        assert!(options("owner", "keys", &disabled).is_empty());
        let d = Draft::new(options("support", "keys", &key)[0], key);
        assert_eq!(
            d.data(),
            Some(
                json!({"key_id":"id","account":"a","amount":"5.000000001","period":"daily","rpm":90})
            )
        );
        let h = json!({"kind":"settle_unfinished","owner":null,"request_id":"r","hold_id":"h","account":"a","confirmed_nanos":"100"});
        let mut d = Draft::new(options("finance", "holds", &h)[0], h);
        d.input.insert("amount", "999".into());
        d.input.insert("reference", "r1".into());
        assert_eq!(d.route(), "approvals/request");
        assert_eq!(d.data().unwrap()["amount_nanos"], "100");
    }
}
