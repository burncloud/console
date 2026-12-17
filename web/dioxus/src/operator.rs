//! Operations uses its own host and cookie. No customer data or operator session is persisted here.
mod actions;
use crate::catalog::{Region, REGIONS};
use crate::ui::{initial, now};
use burncloud_console_web::client::Request;
use dioxus::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy)]
struct Tab {
    path: &'static str,
    en: &'static str,
    zh: &'static str,
    roles: &'static [&'static str],
}
impl Tab {
    fn title(self, r: Region) -> &'static str {
        local(r, self.en, self.zh)
    }
}
fn local(r: Region, en: &'static str, zh: &'static str) -> &'static str {
    if r.code.starts_with("zh") {
        zh
    } else {
        en
    }
}
const FIN: &[&str] = &["finance", "auditor"];
const PRICE: &[&str] = &["catalog", "auditor"];
const TABS: &[Tab] = &[
    Tab {
        path: "stats",
        en: "Overview",
        zh: "用量与收入",
        roles: FIN,
    },
    Tab {
        path: "accounts",
        en: "Customers",
        zh: "客户与余额",
        roles: &["support", "finance", "auditor"],
    },
    Tab {
        path: "keys",
        en: "API keys",
        zh: "密钥与限额",
        roles: &["support", "auditor"],
    },
    Tab {
        path: "catalog",
        en: "Listings",
        zh: "模型上架",
        roles: PRICE,
    },
    Tab {
        path: "prices",
        en: "Prices",
        zh: "渠道价格",
        roles: PRICE,
    },
    Tab {
        path: "price-reviews",
        en: "Price reviews",
        zh: "调价审核",
        roles: PRICE,
    },
    Tab {
        path: "ledger",
        en: "Ledger",
        zh: "资金流水",
        roles: FIN,
    },
    Tab {
        path: "holds",
        en: "Open holds",
        zh: "异常冻结",
        roles: FIN,
    },
    Tab {
        path: "holds/waiting",
        en: "Settlement queue",
        zh: "待结算",
        roles: FIN,
    },
    Tab {
        path: "approvals",
        en: "Approvals",
        zh: "资金审批",
        roles: &["finance"],
    },
    Tab {
        path: "health",
        en: "Service health",
        zh: "服务状态",
        roles: &["auditor"],
    },
    Tab {
        path: "health/history",
        en: "Health history",
        zh: "健康记录",
        roles: &["auditor"],
    },
    Tab {
        path: "audit",
        en: "Audit trail",
        zh: "操作审计",
        roles: &["auditor"],
    },
    Tab {
        path: "reports/audit",
        en: "Audit report",
        zh: "审计报表",
        roles: &["auditor"],
    },
    Tab {
        path: "reports/failures",
        en: "Failed attempts",
        zh: "失败分析",
        roles: &["auditor"],
    },
    Tab {
        path: "reports/official",
        en: "Official price",
        zh: "官方价格",
        roles: PRICE,
    },
    Tab {
        path: "operators",
        en: "Operator roles",
        zh: "运营权限",
        roles: &[],
    },
];

fn tabs(profile: &str) -> impl Iterator<Item = Tab> + '_ {
    TABS.iter()
        .copied()
        .filter(move |tab| profile == "owner" || tab.roles.contains(&profile))
}
#[derive(Default)]
struct Panel {
    username: String,
    account: String,
    profile: String,
    csrf: String,
    busy: bool,
    status: u16,
    selected: &'static str,
    page: u32,
    days: u8,
    filters: BTreeMap<&'static str, String>,
    pending: Option<actions::Draft>,
    receipt: Value,
    reply: Value,
    filter: String,
}
impl Panel {
    fn tab(&self) -> Option<Tab> {
        tabs(&self.profile).find(|v| v.path == self.selected)
    }
    fn days(&self) -> u8 {
        if self.days == 0 {
            1
        } else {
            self.days
        }
    }
    fn field(&self, name: &str) -> &str {
        self.filters.get(name).map_or("", |v| v.trim())
    }
    fn request(&self) -> Result<Request, u16> {
        let name = self.tab().ok_or(403u16)?.path;
        let mut path = format!("/ops/v1/{name}");
        let mut body = None;
        let page = self.page;
        let time = now();
        let days = self.days();
        match name {
            "operators" | "health" | "holds" | "price-reviews" => {}
            "stats" => {
                let _ = write!(path, "?days={days}&page={page}");
                for field in ["account", "channel", "model"] {
                    let value = self.field(field);
                    if !value.is_empty() {
                        if !value
                            .bytes()
                            .all(|v| v.is_ascii_alphanumeric() || b"-._:/".contains(&v))
                        {
                            return Err(422);
                        }
                        let _ = write!(path, "&{field}={value}");
                    }
                }
            }
            "reports/official" => {
                body = Some(
                    json!({"platform":self.field("platform"),"model":self.field("model"),"at_ms":time}),
                );
            }
            "reports/audit" | "reports/failures" => {
                let mut data = json!({"since_ms":time.saturating_sub(u64::from(days)*86_400_000),"until_ms":time});
                if name.ends_with("failures") {
                    data["account"] = json!(self.field("account"));
                }
                body = Some(data);
            }
            _ => {
                let _ = write!(path, "?page={page}");
            }
        }
        Ok(Request {
            id: 0,
            method: if body.is_some() { "POST" } else { "GET" },
            path,
            csrf: Some(self.csrf.clone()),
            body: body.map(|v| v.to_string()),
        })
    }
}

#[cfg(target_arch = "wasm32")]
async fn send(op: Request) -> Result<Value, u16> {
    let controller = web_sys::AbortController::new().map_err(|_| 503u16)?;
    let request = crate::network::prepare(&op, false, true, &controller).map_err(|_| 400u16)?;
    drop(op);
    let (code, raw) = crate::network::fetch(&request, controller)
        .await
        .map_err(|_| 504u16)?;
    if !(200..300).contains(&code) {
        return Err(code);
    }
    serde_json::from_str(&raw).map_err(|_| 502u16)
}
#[cfg(not(target_arch = "wasm32"))]
fn send(_: Request) -> std::future::Ready<Result<Value, u16>> {
    std::future::ready(Err(503))
}

fn failure(mut st: Signal<Panel>, code: u16) {
    let mut state = st.write();
    if code == 401 || code == 403 {
        *state = Panel::default();
    }
    state.busy = false;
    state.status = code;
    state.reply = Value::Null;
}
async fn fetch(mut st: Signal<Panel>) {
    let request = st.read().request();
    let reply = match request {
        Ok(req) => send(req).await,
        Err(code) => Err(code),
    };
    match reply {
        Ok(data) => {
            let mut state = st.write();
            state.reply = data;
            state.busy = false;
            state.status = 200;
        }
        Err(code) => failure(st, code),
    }
}
fn open(mut st: Signal<Panel>, tab: &'static str, page: u32) {
    {
        let mut panel = st.write();
        if panel.busy {
            return;
        }
        if panel.selected != tab {
            panel.filters.clear();
            panel.filter.clear();
        }
        panel.pending = None;
        panel.receipt = Value::Null;
        panel.page = page;
        panel.selected = tab;
        panel.status = 0;
        panel.reply = Value::Null;
        if matches!(tab, "reports/official" | "reports/failures") && panel.filters.is_empty() {
            return;
        }
        panel.busy = true;
    }
    spawn(fetch(st));
}
fn logout(mut st: Signal<Panel>) {
    let csrf = st.read().csrf.clone();
    *st.write() = Panel {
        busy: true,
        ..Panel::default()
    };
    spawn(async move {
        let result = send(Request {
            id: 0,
            method: "DELETE",
            path: "/ops/v1/session".into(),
            csrf: Some(csrf),
            body: Some("{}".into()),
        })
        .await;
        failure(st, result.err().unwrap_or_default());
    });
}
async fn authenticate(mut st: Signal<Panel>, body: String) -> Result<(), u16> {
    let meta = send(Request {
        id: 0,
        method: "POST",
        path: "/ops/v1/session".into(),
        csrf: Some("login".into()),
        body: Some(body),
    })
    .await?;
    if meta["role"] != "admin" {
        return Err(403);
    }
    let value = |k: &str| {
        meta[k]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or(403u16)
    };
    let csrf = value("csrf")?;
    let role = send(Request {
        id: 0,
        method: "GET",
        path: "/ops/v1/access".into(),
        csrf: Some(csrf.clone()),
        body: None,
    })
    .await?;
    let profile = role["profile"].as_str().ok_or(403u16)?;
    let selected = tabs(profile).next().ok_or(403u16)?.path;
    *st.write() = Panel {
        username: value("username")?,
        account: value("account")?,
        profile: profile.into(),
        csrf,
        selected,
        busy: true,
        ..Panel::default()
    };
    fetch(st).await;
    Ok(())
}
fn sign_in(mut st: Signal<Panel>, r: Region) -> Element {
    let w = r.w;
    let disabled = st.read().busy || !cfg!(target_arch = "wasm32");
    let login = move || {
        if st.read().busy {
            return;
        }
        let Some((username, password)) = crate::ui::credentials() else {
            return;
        };
        let body = json!({"username":username,"password":password}).to_string();
        st.write().busy = true;
        spawn(async move {
            if let Err(code) = authenticate(st, body).await {
                failure(st, code);
            }
        });
    };
    let mut enter = login;
    let mut click = login;
    rsx! {div{class:"auth",
        div{class:"auth-art",img{src:"/console-glass.svg",alt:"BurnCloud"}}
        div{class:"auth-panel",id:"ops-login",
            h1{{local(r,"Operations","运营控制台")}}
            div{id:"auth",role:"form",onkeydown:move|ev|if ev.key()==Key::Enter{ev.prevent_default();enter();},
            label{"{w.username}" input{id:"username",name:"username",autocomplete:"username",required:true,disabled}}
            label{"{w.password}" input{id:"password",name:"password",r#type:"password",autocomplete:"current-password",required:true,disabled}}
            button{class:"primary",r#type:"button",onclick:move|_|click(),disabled,"{w.login}"}
            }
        }
    }}
}

fn display(key: &str, value: &Value) -> String {
    if value.is_null() {
        return "—".into();
    }
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned);
    if matches!(
        key,
        "price_in"
            | "price_out"
            | "charged"
            | "available"
            | "deposited"
            | "held"
            | "held_nanos"
            | "confirmed_nanos"
            | "spend"
            | "amount_nanos"
    ) {
        if let Ok(cash) = text.parse::<i64>() {
            let minus = if cash < 0 { "−" } else { "" };
            return format!("{minus}{}", crate::catalog::dollars(cash.unsigned_abs()));
        }
    }
    text
}
fn fields(value: &Value) -> Element {
    let Some(obj) = value.as_object() else {
        return rsx! {bdi{"{value}"}};
    };
    rsx! {div{class:"facts",style:"grid-template-columns:repeat(auto-fit,minmax(min(100%,180px),1fr))",
        for (key,item) in obj.iter().filter(|(_,v)|!v.is_array() && !v.is_object()){
            div{style:"min-width:0;overflow-wrap:anywhere",
                span{"{key}"} bdi{dir:"auto",{display(if key=="cached" && obj.contains_key("price_in"){"price_in"}else{key},item)}}
            }
        }
    }}
}
fn records(st: Signal<Panel>, r: Region, label: &str, rows: &[Value], term: &str) -> Element {
    let list = rows
        .iter()
        .filter(|item| term.is_empty() || item.to_string().to_lowercase().contains(term))
        .collect::<Vec<_>>();
    rsx! {
        h3{"{label} · {list.len()}"}
        div{class:"records",
            for item in list{
                article{class:"ops-record",
                    {fields(item)}
                    {actions::buttons(st,r,item)}
                    if let Some(obj)=item.as_object(){
                     for (name,nested) in obj.iter().filter(|(_,v)|v.is_object()){
                        h4{"{name}"}{fields(nested)}
                     }
                    }
                }
            }
        }
    }
}
fn result(st: Signal<Panel>, r: Region, data: &Value, term: &str) -> Element {
    let filter = term.trim().to_lowercase();
    if let Some(rows) = data.as_array() {
        return records(st, r, "Items", rows, &filter);
    }
    let Some(obj) = data.as_object() else {
        return rsx! {};
    };
    rsx! {
        {fields(data)}
        for (name,value) in obj{
            if let Some(rows)=value.as_array(){{records(st,r,name,rows,&filter)}}
            else if value.is_object(){h3{"{name}"}{fields(value)}}
        }
    }
}
fn report(mut st: Signal<Panel>, r: Region, s: &Panel, tab: Tab) -> Element {
    let w = r.w;
    if let Some(d) = &s.pending {
        return actions::edit(st, r, d);
    }
    let name = tab.path;
    let page = s.page;
    let inputs: &[&'static str] = match name {
        "stats" => &["account", "model", "channel"],
        "reports/official" => &["platform", "model"],
        "reports/failures" => &["account"],
        _ => &[],
    };
    let more = s.reply["more"].as_bool().unwrap_or(false);
    rsx! {
        div{class:"table-head",h2{{tab.title(r)}}button{class:"outline",disabled:s.busy,onclick:move |_|open(st,name,0),"{w.refresh}"}}
        if !s.receipt.is_null(){div{id:"ops-receipt",role:"status",h3{{local(r,"Server receipt","服务器回执")}}{fields(&s.receipt)}}}
        if name=="price-reviews"{button{class:"link",disabled:s.busy,onclick:move|_|open(st,"prices",0),{local(r,"Review candidate prices →","查看并审批候选价格 →")}}}
        if name=="prices"{p{"USD · 1M Token"}}
        if matches!(name,"stats"|"reports/audit"|"reports/failures"){
            div{class:"tabs",for n in [1,7,30]{
                button{disabled:s.busy,"aria-pressed":(s.days()==n).to_string(),onclick:move |_|{st.write().days=n;open(st,name,0);},"{n}d"}
            }}
        }
        div{class:"actions",
            for &field in inputs{
                label{"{field}" input{maxlength:128,value:s.field(field),disabled:s.busy,oninput:move|e|{st.write().filters.insert(field,e.value());}}}
            }
            if !inputs.is_empty(){button{class:"primary",disabled:s.busy,onclick:move |_|open(st,name,0),"{w.confirm}"}}
        }
        if !s.reply.is_null(){
            input{r#type:"search",style:"width:100%",placeholder:local(r,"Filter this page","筛选本页"),value:"{s.filter}",oninput:move|e|st.write().filter=e.value()}
            {result(st,r,&s.reply,&s.filter)}
        }
        div{class:"actions",
            if page>0{button{class:"link",disabled:s.busy,onclick:move |_|open(st,name,page-1),"← {w.previous}"}}
            if more{button{class:"link",disabled:s.busy,onclick:move |_|open(st,name,page.saturating_add(1)),"{w.next} →"}}
        }
    }
}

#[component]
pub fn Desk(locale: usize) -> Element {
    let r = REGIONS[locale];
    let w = r.w;
    let st = use_signal(Panel::default);
    let style = use_signal(initial);
    let s = st.read();
    let message = match s.status {
        _ if s.busy => "…",
        401 | 403 => w.sign_error,
        409 => w.duplicate,
        400 | 422 => w.bad,
        429 => w.retry,
        0 | 200 => "",
        _ => w.api_error,
    };
    rsx! {div{class:"machine operations",
        div{class:"bezel",div{class:"glass",
            header{id:"top",
                strong{dir:"ltr","BurnCloud · OPS"}
                div{class:"utilities",
                   if s.csrf.is_empty(){
                    select{"aria-label":w.region,value:r.code,
                        onchange:move|e|{if let Some(choice)=REGIONS.iter().find(|v|v.code==e.value()){crate::ui::go(*choice,"ops");}},
                        for lang in REGIONS{option{value:lang.code,selected:lang.code==r.code,"{lang.name}"}}
                    }
                   }
                   div{id:"shade",if !style.read().classic{{crate::screen::tint(style,r,&style.read())}}}
                }
            }
            main{id:"body",
                section{class:"page",style:"min-width:0",
                    if let Some(tab)=s.tab(){
                        div{class:"banner",bdi{"{s.username} · {s.profile}"}code{"{s.account}"}button{class:"link",disabled:s.busy,onclick:move |_|logout(st),"{w.logout}"}}
                        p{role:"status","{message}"}
                        div{class:"pane",
                            select{class:"section-picker","aria-label":w.menu,disabled:s.busy,value:tab.path,
                                 onchange:move |e|{
                                     let target=tabs(&st.peek().profile).find(|item|item.path==e.value());
                                     if let Some(item)=target{open(st,item.path,0);}
                                 },
                                 for item in tabs(&s.profile){option{value:item.path,selected:item.path==tab.path,{item.title(r)}}}
                             }
                             nav{class:"side",for entry in tabs(&s.profile){
                                button{class:"link","data-tab":entry.path,disabled:s.busy,"aria-current":crate::ui::active(tab.path==entry.path),
                                    onclick:move |_|open(st,entry.path,0),{entry.title(r)}}
                            }}
                            div{class:"dash",{report(st,r,&s,tab)}}
                        }
                    }else{
                        {sign_in(st,r)}
                        p{role:"status","{message}"}
                    }
                }
            }
        }}
        if style.read().classic{{crate::screen::hardware(style,r,&style.read(),true)}}
    }}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_financial_actions_for_support() {
        assert!(!tabs("support").any(|t| t.path == "approvals"));
        assert!(tabs("finance").any(|t| t.path == "approvals"));
        assert!(tabs("unknown").next().is_none());
    }
    #[test]
    fn filters_stay_inside_the_stats_contract() {
        let mut p = Panel {
            profile: "owner".into(),
            selected: "stats",
            ..Panel::default()
        };
        p.filters.insert("model", "foo&days=1".into());
        assert!(p.request().is_err());
        p.filters.insert("model", "deepseek-v4-flash".into());
        assert_eq!(
            p.request().unwrap().path,
            "/ops/v1/stats?days=1&page=0&model=deepseek-v4-flash"
        );
    }
}
