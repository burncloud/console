//! Signed-in customer pages. Only the shared Console client handles the protocol.
mod chat;
pub(crate) mod identity;
pub(crate) mod labels;
mod usage;
mod workspace;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn receipt(r: Region) -> &'static str {
    labels::labels(r).receipt
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn charge(r: Region) -> &'static str {
    chat::charge(r)
}
use crate::catalog::{dollars, Region, State, REGIONS};
use crate::ui::{active, bridge, go, heading, icon, now, replace};
use burncloud_console_web::{
    client::{Action, Client, Entry, Fault, Preference, Request},
    time::{UnixMillis, UsageWindow, UtcOffset},
};
use dioxus::prelude::*;

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) api: Client,
    range: Option<UsageWindow>,
    request_draft: String,
    request_filter: Option<String>,
    complete: bool,
    identity: identity::Identity,
    chat: chat::Chat,
    waiting: bool,
    ready: bool,
    error: Option<Fault>,
    pending: Option<Change>,
    prefix: String,
    revealed: Option<String>,
    generation: u64,
    #[cfg(target_arch = "wasm32")]
    guard: Option<Guard>,
}

impl Session {
    fn window(&self) -> UsageWindow {
        self.range.unwrap_or(UsageWindow::Last7Days)
    }
}
#[derive(Clone, Copy)]
enum Change {
    Create,
    Prefer(Preference),
    Key(usize, bool),
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn send(op: Request) -> Option<(u16, String)> {
    let controller = web_sys::AbortController::new().ok()?;
    let request = crate::network::prepare(&op, false, false, &controller).ok()?;
    drop(op);
    crate::network::fetch(&request, controller).await.ok()
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn send(_: Request) -> std::future::Ready<Option<(u16, String)>> {
    std::future::ready(None)
}

#[cfg(target_arch = "wasm32")]
fn reveal(mut session: Signal<Session>, key: String) {
    use wasm_bindgen::{closure::Closure, JsCast};
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(doc) = window.document().filter(|d| !d.hidden()) else {
        return;
    };
    let generation = session.read().generation;
    let hide = Closure::<dyn FnMut()>::own_aborting(move || {
        if session.read().generation == generation {
            session.write().revealed = None;
        }
    });
    let Ok(timer) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        hide.as_ref().unchecked_ref(),
        60_000,
    ) else {
        return;
    };
    if doc
        .add_event_listener_with_callback("visibilitychange", hide.as_ref().unchecked_ref())
        .is_err()
    {
        window.clear_timeout_with_handle(timer);
        return;
    }
    let mut state = session.write();
    state.guard = Some(Guard { hide, timer });
    state.revealed = Some(key);
}
#[cfg(target_arch = "wasm32")]
struct Guard {
    hide: wasm_bindgen::closure::Closure<dyn FnMut()>,
    timer: i32,
}
#[cfg(target_arch = "wasm32")]
impl Drop for Guard {
    fn drop(&mut self) {
        use wasm_bindgen::JsCast;
        if let Some(w) = web_sys::window() {
            w.clear_timeout_with_handle(self.timer);
            if let Some(doc) = w.document() {
                let _ = doc.remove_event_listener_with_callback(
                    "visibilitychange",
                    self.hide.as_ref().unchecked_ref(),
                );
            }
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn reveal(_: Signal<Session>, _: String) {}

async fn transact(mut session: Signal<Session>, action: Action) -> Result<(), Fault> {
    let ledger = matches!(action, Action::Ledger { .. });
    if matches!(action, Action::Logout) {
        session.write().identity = identity::Identity::default();
    }
    let op = session.write().api.request(action)?;
    complete(session, op, ledger).await
}

async fn complete(
    mut session: Signal<Session>,
    mut op: Request,
    ledger: bool,
) -> Result<(), Fault> {
    let id = op.id;
    if let Err(error) = identity::upgrade(session, &mut op).await {
        session.write().api.abort_for(id);
        return Err(error);
    }
    let Some((status, body)) = send(op).await else {
        session.write().api.abort_for(id);
        return Err(Fault::Protocol);
    };
    session.write().api.receive_for(id, status, &body)?;
    if ledger {
        session.write().complete = true;
    }
    if let Some(url) = session.write().api.take_checkout() {
        #[cfg(target_arch = "wasm32")]
        web_sys::window()
            .ok_or(Fault::Protocol)?
            .location()
            .set_href(&url)
            .map_err(|_| Fault::Protocol)?;
        #[cfg(not(target_arch = "wasm32"))]
        let _ = url;
    }
    let plaintext = session.write().api.take_plaintext();
    if let Some(key) = plaintext {
        session.write().identity = identity::Identity::default();
        reveal(session, key);
    }
    Ok(())
}

fn start_top_up(session: Signal<Session>, amount: String) {
    start_direct(session, false, move |api| api.top_up(&amount));
}

fn start_direct(
    mut session: Signal<Session>,
    ledger: bool,
    begin: impl FnOnce(&mut Client) -> Result<Request, Fault> + 'static,
) {
    {
        let mut data = session.write();
        if data.waiting {
            return;
        }
        data.waiting = true;
        data.error = None;
    }
    spawn(async move {
        let started = begin(&mut session.write().api);
        let result = match started {
            Ok(op) => complete(session, op, ledger).await,
            Err(fault) => Err(fault),
        };
        let mut data = session.write();
        data.waiting = false;
        if let Err(fault) = result {
            data.error = Some(fault);
        }
    });
}

fn mark_auth(state: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(root) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.document_element())
    {
        let _ = root.set_attribute("data-auth", state);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = state;
}

async fn signed_in() -> bool {
    let mut api = Client::default();
    let Ok(request) = api.request(Action::Session) else {
        return false;
    };
    let Some((status, body)) = send(request).await else {
        return false;
    };
    api.receive(status, &body).is_ok() && api.username().is_some()
}

fn enter_console(r: Region) {
    mark_auth("in");
    if crate::market::query("local").as_deref() == Some("pilot") {
        replace(r, "console/nodes");
    } else if crate::market::query("model").is_some() {
        crate::ui::replace_path(&resume(r, "console/play"));
    } else {
        replace(r, "console");
    }
}

fn start(
    mut session: Signal<Session>,
    r: Region,
    actions: Vec<Action>,
    next: Option<&'static str>,
) {
    {
        let mut data = session.write();
        if data.waiting {
            return;
        }
        data.generation = data.generation.wrapping_add(1);
        data.revealed = None;
        data.waiting = true;
        data.error = None;
        data.pending = None;
        data.prefix.clear();
    }
    spawn(async move {
        for action in actions {
            if let Err(fault) = transact(session, action).await {
                if next == Some("console") && signed_in().await {
                    enter_console(r);
                    return;
                }
                let mut data = session.write();
                data.waiting = false;
                data.ready = true;
                data.error = Some(fault);
                mark_auth(if data.api.username().is_some() {
                    "in"
                } else {
                    "out"
                });
                return;
            }
        }
        if let Some(dest) = next {
            if dest == "console" {
                enter_console(r);
            } else {
                go(r, dest);
            }
        }
        let mut data = session.write();
        data.waiting = false;
        data.ready = true;
        if data.api.username().is_some() {
            mark_auth("in");
        } else if next.is_none() {
            mark_auth("out");
        }
    });
}

fn load(mut session: Signal<Session>, r: Region, slug: &str) {
    let mut actions = vec![Action::Session];
    let window = session.peek().window();
    {
        let mut state = session.write();
        state.request_filter = None;
        state.request_draft.clear();
        state.complete = false;
    }
    let offset = usage::zone();
    let now = UnixMillis(now());
    match slug {
        "console/nodes" => {}
        "console/keys" => actions.push(Action::Keys(0)),
        "console/profile" => actions.push(Action::Preference),
        "console/play" => actions.push(Action::Balance),
        _ => {
            actions.push(Action::Balance);
            if let Some(offset) = offset {
                actions.push(Action::Usage {
                    window,
                    offset,
                    now,
                });
                actions.push(Action::Ledger {
                    window,
                    offset,
                    now,
                });
            }
            if slug == "console" {
                actions.push(Action::Prices);
            }
        }
    }
    start(session, r, actions, None);
}

#[component]
pub fn Live(locale: usize, route: String, st: Signal<State>) -> Element {
    let r = REGIONS[locale];
    let label = r.w;
    let mut session = use_signal(|| {
        let mut data = Session::default();
        if cfg!(target_arch = "wasm32") && matches!(route.as_str(), "login" | "register") {
            data.waiting = true;
        }
        data
    });
    let mut path = use_signal(|| route.clone());
    let mut place = use_signal(|| locale);
    if path() != route {
        path.set(route.clone());
    }
    if place() != locale {
        place.set(locale);
    }
    use_effect(move || {
        let path = path();
        let r = REGIONS[place()];
        if path.starts_with("console") {
            mark_auth("pending");
            load(session, r, &path);
        } else if matches!(path.as_str(), "login" | "register") {
            spawn(async move {
                if signed_in().await {
                    enter_console(r);
                    return;
                }
                session.write().waiting = false;
            });
        }
    });
    let mut site = st;
    use_effect(move || {
        let signed = session.read().api.account().is_some();
        if signed != site.peek().market.signed {
            site.write().market.signed = signed;
        }
    });
    let state = session.read();
    let login = matches!(route.as_str(), "login" | "register");
    let prompt = notice(state.error, state.waiting, &route, r);
    if login {
        return auth(
            session,
            r,
            &st.read(),
            route == "register",
            prompt,
            state.error.is_some(),
        );
    }
    if cfg!(target_arch = "wasm32") && !state.ready {
        return rsx! {section{class:"page signed-out pending",
          {icon("profile","new-only")}
          {heading(label.console,"CONTROL ROOM")}
          p{role:"status","…"}
        }};
    }
    let Some(user) = state.api.username() else {
        return rsx! {
          section{class:"page signed-out",
            {icon("profile","new-only")}
            {heading(label.console,"CONTROL ROOM")}
            p{role:"status",if prompt.is_empty(){"{label.description}"}else{"{prompt}"}}
            div{class:"actions",
             a{class:"primary",href:if route=="console/nodes"{r.with_query("login","local=pilot")}else{resume(r,"login")},"{label.login}"}
             a{class:"outline",href:if route=="console/nodes"{r.with_query("register","local=pilot")}else{resume(r,"register")},"{label.register}"}
            }
            a{class:"link refresh-view",href:resume(r,&route),"{label.refresh}"}
          }
          {console_shell(r, &route)}
        };
    };
    let body = match route.as_str() {
        "console/nodes" => rsx! {crate::deployment::Devices{key:"{user}",locale,session}},
        "console/keys" => keys(session, r, &state),
        "console/profile" => settings(st, session, r, &state),
        "console/play" => chat::view(session, st, r, &state),
        _ => statement(session, r, &state, route == "console"),
    };
    rsx! {
     section{class:"page customer-space",
      style { dangerous_inner_html: workspace::STYLE }
      div{class:"customer-bar",
        h1{"{label.console}"}
        bdi{class:"customer-name",title:"{user}",{icon("profile","new-only")}span{"{user}"}}
        button{class:"link",disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::Logout],Some("login")),"{label.logout}"}
      }
      p{class:"customer-status",role:"status","{prompt}"}
      div{class:"pane",
       {workspace::navigation(r,&route)}
       div{class:"dash","data-view":route.clone(),{body}
         {confirmation(session,r,&state)}
         a{class:"link refresh-view",href:resume(r,&route),"{label.refresh}"}
       }
      }
     }
    }
}

fn notice(error: Option<Fault>, waiting: bool, route: &str, region: Region) -> &'static str {
    let words = region.w;
    let login = matches!(route, "login" | "register");
    match error {
        Some(Fault::Http(409)) if route == "register" => labels::username_taken(region),
        Some(Fault::Unauthorized | Fault::Invalid) if login => words.sign_error,
        Some(Fault::Unauthorized) => words.signin,
        Some(Fault::RateLimited) => words.retry,
        Some(_) => words.api_error,
        None if waiting => "…",
        None => "",
    }
}

fn resume(r: Region, dest: &str) -> String {
    if crate::market::query("local").as_deref() == Some("pilot") {
        return r.with_query(dest, "local=pilot");
    }
    if let Some(id) = crate::market::query("model") {
        crate::market::link(r, dest, &id)
    } else {
        r.href(dest)
    }
}

const CUSTOMER_AUTH: &str = r"
#customer-auth{min-width:0;overflow-wrap:anywhere;gap:clamp(2rem,6vw,5rem);max-width:1160px}
#customer-auth .auth-art{max-width:31rem;justify-self:center}
#customer-auth .auth-panel{min-width:0;max-width:26rem}
#customer-auth h1{margin:0 0 1.6rem;font-size:clamp(1.75rem,3vw,2.35rem)}
#customer-auth #auth{gap:1.1rem;grid-template-columns:minmax(0,1fr)}
#customer-auth .account-field{min-width:0;display:grid;gap:.45rem}
#customer-auth #auth label{font-size:1rem;font-weight:600;line-height:1.4}
#customer-auth #auth input{min-width:0;max-width:100%;min-height:48px;padding-inline:.9rem;font-size:1rem}
#customer-auth .field-help{font-size:.9rem;line-height:1.55;color:var(--soft)}
#customer-auth #hint{font-size:.95rem;line-height:1.5}
#customer-auth #hint[role=alert]{color:var(--field-error)}
#customer-auth{--field-error:#ffb4a8}
:root[data-color=day] #customer-auth{--field-error:#9f1d16}
#customer-auth #auth input[aria-invalid=true]{border-color:var(--field-error)}
#customer-auth .auth-switch{display:flex;flex-wrap:wrap;gap:.1rem .55rem;align-items:center;justify-content:center;margin-top:1rem;color:var(--soft)}
#customer-auth .auth-switch a{display:inline-flex;justify-content:center;align-items:center;min-width:44px;min-height:44px}
#customer-auth #auth button{min-height:48px;white-space:normal}
:root[data-edition=modern] #customer-auth #auth button.primary{background:var(--hi);color:var(--ink);box-shadow:none}
:root[data-edition=modern] #customer-auth #auth button.primary:hover{filter:brightness(1.08)}
@media(max-width:850px){
  #customer-auth{display:flex;flex-direction:column;align-items:stretch;justify-content:flex-start;padding-block:clamp(1.5rem,6vh,3.5rem)}
  #customer-auth .auth-art{display:none}
  #customer-auth .auth-panel{margin:0 auto}
  #customer-auth h1{margin-bottom:1.25rem}
}
@media(max-height:560px){
  #customer-auth{min-height:0;padding-block:1rem}
  #customer-auth #auth{gap:.75rem}
  #customer-auth .auth-switch{margin-top:.35rem}
}
";

fn password_unit(r: Region) -> &'static str {
    match r.code {
        "zh-cn" => "字节",
        "zh-tw" => "位元組",
        "ko" => "바이트",
        "ja" => "バイト",
        "fr" => "octets",
        "de" => "Byte",
        "it" | "vi" => "byte",
        "ru" => "байт",
        "bg" => "байта",
        "tr" => "bayt",
        "pl" => "bajtów",
        "fa" => "بایت",
        "ar" => "بايت",
        _ => "bytes",
    }
}

fn auth(
    session: Signal<Session>,
    r: Region,
    view: &State,
    signup: bool,
    prompt: &str,
    error: bool,
) -> Element {
    let label = r.w;
    let image = if !view.classic {
        "/console-glass.svg"
    } else if view.green {
        "/terminal.svg"
    } else {
        "/terminal-amber.svg"
    };
    let autocomplete = if signup {
        "new-password"
    } else {
        "current-password"
    };
    let bytes = password_unit(r);
    let disabled = session.read().waiting;
    let submit = move || {
        if session.read().waiting {
            return;
        }
        let Some((username, password)) = crate::ui::credentials() else {
            return;
        };
        let action = if signup {
            Action::Register { username, password }
        } else {
            Action::Login { username, password }
        };
        start(session, r, vec![action], Some("console"));
    };
    let taken = signup && error && prompt == labels::username_taken(r);
    let invalid = error && prompt == label.sign_error;
    let hint = rsx! {
        div{id:"hint",role:if error{"alert"}else{"status"},class:if signup && error{"auth-error"}else{""},"{prompt}"}
    };
    let field_hint = |field: &'static str, warn: bool| match (signup, warn) {
        (true, true) => Some(format!("{field} hint")),
        (true, false) => Some(field.to_string()),
        (false, true) => Some("hint".to_string()),
        (false, false) => None,
    };
    rsx! {
      style{dangerous_inner_html:CUSTOMER_AUTH}
      section{class:"auth",id:"customer-auth","aria-labelledby":"auth-title",
       div{class:"auth-art",img{id:"computer",src:image,alt:""}}
       div{class:"auth-panel",
        h1{id:"auth-title",if signup{"{label.signup}"}else{"{label.signin}"}}
        form{id:"auth",method:"post",action:if signup{"/console/v1/register"}else{"/console/v1/session"},
          "aria-busy":disabled.to_string(),onsubmit:move|ev|{ev.prevent_default();submit();},
          div{class:"account-field",
            label{r#for:"username","{label.username}"}
            input{id:"username",name:"username",dir:"ltr",autocomplete:"username",required:true,disabled,
                minlength:3,maxlength:96,spellcheck:false,autocapitalize:"off",
                "aria-invalid":(taken || invalid).to_string(),"aria-describedby":field_hint("username-help",taken || invalid)}
            if signup{
              small{id:"username-help",class:"field-help",
                match r.code{
                  "zh-cn"=>rsx!{"3–96 个字符，首位为英文字母或数字。还可使用 " bdi{dir:"ltr","_ - @ ."}},
                  "en"=>rsx!{"3–96 characters. Start with a letter (A–Z, a–z) or number. You can also use " bdi{dir:"ltr","_ - @ ."}},
                  _=>rsx!{bdi{dir:"ltr","3–96 · a–z A–Z 0–9 _ - @ ."}}
                }
              }
            }
            if taken{{hint.clone()}}
          }
          div{class:"account-field",
            label{r#for:"password","{label.password}"}
            input{id:"password",name:"password",dir:"ltr",autocomplete,r#type:"password",required:true,disabled,maxlength:256,
                "aria-invalid":invalid.to_string(),"aria-describedby":field_hint("password-help",invalid)}
            if signup{small{id:"password-help",class:"field-help",bdi{"10–256 {bytes}"}}}
            if !taken{{hint}}
          }
          button{r#type:"submit",class:"primary",disabled,if signup{"{label.register}"}else{"{label.login}"}}
        }
        div{class:"auth-switch",
          if matches!(r.code,"en"|"zh-cn"){
            span{if signup{{crate::download::text(r,"Already have an account?","已有账户？")}}
                 else{{crate::download::text(r,"New to BurnCloud?","首次使用奔云？")}}}
          }
          if signup{a{class:"link",href:resume(r,"login"),"{label.login}"}}
          else{a{class:"link",href:resume(r,"register"),"{label.register}"}}
        }
       }
      }
    }
}
fn signed(amount: i64) -> String {
    let sign = if amount < 0 { "−" } else { "" };
    format!("{sign}{}", dollars(amount.unsigned_abs()))
}
async fn credited(id: &str) -> bool {
    if id.len() != 36
        || !id
            .strip_prefix("pay_")
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return false;
    }
    let request = Request {
        id: 0,
        method: "GET",
        path: format!("/console/v1/payments?id={id}"),
        csrf: None,
        body: None,
    };
    let Some((200, body)) = send(request).await else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&body)
        .is_ok_and(|v| v["payment_id"] == id && v["status"] == "credited")
}

#[component]
fn TopUp(session: Signal<Session>, zh: bool) -> Element {
    let paid = crate::market::query("paid");
    let confirmed = use_resource(|| async {
        if crate::market::query("paid").as_deref() == Some("1") {
            return credited(&crate::market::query("id").unwrap_or_default()).await;
        }
        false
    });
    let waiting = session.read().waiting;
    rsx! {
        match paid.as_deref() {
            Some("0") => rsx!{p{class:"banner",role:"status",if zh{"已取消 Stripe 支付。"}else{"Stripe Checkout canceled."}}},
            Some("1") => rsx!{p{class:"banner",role:"status",
                if confirmed() == Some(true) { if zh{"充值已到账。"}else{"Wallet credited."} }
                else if zh{"充值尚未确认，请稍后刷新。"}else{"Top-up not yet confirmed. Reload to check again."}
            }},
            _ => rsx!{},
        }
        form{id:"topup",onsubmit:move |ev|{
            ev.prevent_default();
            if let Some(amount) = ev.values().get("amount") { start_top_up(session, amount.as_value()); }
        },
          label{if zh{"充值 USD（最低 $1.00）"}else{"Top up USD (min $1.00)"}
            input{name:"amount",dir:"ltr",r#type:"number",inputmode:"decimal",min:"1.00",step:"0.01",required:true,placeholder:"10.00",disabled:waiting}
          }
          button{r#type:"submit",class:"primary",disabled:waiting,
            if zh{"前往 Stripe 支付"}else{"Pay with Stripe"}
          }
        }
    }
}

fn statement(session: Signal<Session>, r: Region, state: &Session, overview: bool) -> Element {
    let label = r.w;
    let api = &state.api;
    let filtered = state.request_filter.is_some();
    let usage = api
        .usage(state.window())
        .filter(|_| state.complete && !filtered);
    let values = [
        (label.funds, api.available().map(signed)),
        (label.held, api.held().map(dollars)),
        (label.spend, usage.map(|u| dollars(u.amount))),
    ];
    rsx! {
      if overview {
          div{class:"overview-period",{usage::controls(session,r,state,true)}}
      } else {
          {usage::controls(session,r,state,false)}
      }
      if !filtered {
      div{class:"stats",
        for (title,total) in values{
           div{small{"{title}"}b{dir:"ltr",{total.unwrap_or_else(||"—".into())}}}
        }
      }
      }
      if overview {
          if usage.is_some_and(|u|u.requests==0) {
             {workspace::first_call(r)}
          }
          TopUp { session, zh: r.code.starts_with("zh") }
      }
      if let Some(u)=usage{
        div{class:"facts",
           div{span{"{label.requests}"}b{"{u.requests}"}}
           div{span{"{label.uncached} · Token"}b{"{u.input_tokens}"}}
           div{span{"{label.cached} · Token"}b{"{u.cached_input_tokens}"}}
           div{span{"{label.output} · Token"}b{"{u.output_tokens}"}}
           {usage::accuracy(r,u.estimated_requests,u.unknown_requests)}
        }
      }
      if state.complete{
      if !overview && !filtered {
          p { class:"ledger-help",
              if r.code.starts_with("zh") { "冻结金额暂不可用，不计入已结算扣费。仅凭冻结金额无法判断单笔请求的结算状态。" }
              else { "On-hold funds are unavailable and excluded from settled charges. A hold alone cannot confirm a specific request." }
          }
      }
      div{class:"table-head ledger-title",h2{
          if filtered {if r.code.starts_with("zh"){"请求账单"}else{"Request receipt"}}
          else {"{label.recent}"}
        }{usage::export(session,r,state)}
      }
      if overview {
          div{class:"records",
            for item in api.ledger(){
              details{open:filtered,
                summary{bdi{"{item.kind} · "{item.model.as_deref().unwrap_or("—")}} bdi{{dollars(item.amount)}}}
                code{dir:"ltr",style:"overflow-wrap:anywhere",{usage::timestamp(item.at)}" · {item.reference}"}
                {usage::breakdown(r,item)}
              }
            }
          }
      } else {
          {usage::records(r,state)}
      }
      div{class:"actions ledger-pages",dir:"ltr",
        if api.has_prev(){button{class:"outline","aria-label":if r.code.starts_with("zh"){"上一页"}else{"Previous page"},disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::PrevLedger],None),"←"}}
        if api.has_next(){button{class:"outline","aria-label":if r.code.starts_with("zh"){"下一页"}else{"Next page"},disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::NextLedger],None),"→"}}
      }
      }
      if overview{
        h2{"{label.pricing} · {label.price_unit}"}
        div{class:"records",
          for rate in api.prices(){
            details{summary{bdi{"{rate.model} · {rate.channel}"}}
              p{"{label.uncached} · "{dollars(rate.input)}}
              p{"{label.cached} · "{dollars(rate.cached_input)}}
              p{"{label.output} · "{dollars(rate.output)}}
            }
          }
        }
      }
    }
}

fn index(preference: Preference) -> usize {
    match preference {
        Preference::Cheapest => 0,
        Preference::Stable => 1,
        Preference::Quality => 2,
    }
}
const PROFILE: &str = r"
.profile-settings{min-width:0;overflow-wrap:anywhere;max-width:56rem}
.profile-settings .account-label{color:var(--soft);margin-block:1.25rem .5rem;font-size:.95rem}
.profile-settings .account-id{
  display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:.4rem .75rem;
  margin:0 0 2rem;padding:.5rem 1rem;border:1px solid var(--line);background:var(--control)
}
.profile-settings .account-id code{font:400 .95rem/1.5 var(--mono);overflow-wrap:anywhere;user-select:all}
.profile-settings .account-id button,.profile-settings+.prompt button{min-height:44px;min-width:44px}
.profile-settings .subtext{line-height:1.6;max-width:65ch;color:var(--body);margin:.65rem 0 0}
.profile-settings .preferences button{min-width:0;line-height:1.45;white-space:normal;align-content:start}
.profile-settings .preferences .choice-title{display:flex;flex-wrap:wrap;gap:.25rem .6rem;align-items:center}
.profile-settings .preferences button[aria-pressed = true]{border-color:var(--hi);color:var(--hi)}
.profile-settings .preferences button small{color:var(--body);font-size:.92rem}
.profile-settings+.prompt{padding:1rem;max-width:56rem}
.profile-settings+.prompt h2{font-size:1.125rem}
.profile-settings+.prompt .actions{display:flex;flex-wrap:wrap;gap:.6rem;margin-top:.8rem}
@media(max-width:840px){
  .dash .profile-settings .preferences{grid-template-columns:minmax(0,1fr);gap:.65rem}
  .dash .profile-settings .preferences button{
    display:flex;flex-wrap:wrap;align-items:center;justify-content:flex-start;
    min-height:60px;padding:.8rem;gap:.3rem .65rem
  }
  .profile-settings .preferences .choice-title{flex:1 1 auto}
  .profile-settings .account-id{margin-bottom:1.45rem}
  .profile-settings+.prompt button{flex:1 1 5rem}
}
@media(max-width:440px){
  .profile-settings .account-id{padding:.65rem .8rem .25rem}
  .dash .profile-settings .account-id code{font-size:.875rem}
}
";

fn settings(
    st: Signal<State>,
    mut session: Signal<Session>,
    r: Region,
    state: &Session,
) -> Element {
    let label = r.w;
    let current = state.api.preference();
    rsx! {
      style{dangerous_inner_html:PROFILE}
      section{class:"profile-settings","aria-labelledby":"settings-title",
       h2{id:"settings-title","{label.settings}"}
       if let Some(account) = state.api.account() {
          p{class:"account-label",
             match r.code{
               "en"=>rsx!{"Account ID"},
               "zh-cn"=>rsx!{"账户 ID"},
               _=>rsx!{"ID"}
             }
          }
          div{class:"model-id account-id",
            code{dir:"ltr","{account}"}
            {crate::ui::copy_button(st,label.copy,label.copied,account.to_owned())}
          }
       }
       h3{id:"preference-label","{label.priority}"}
       p{id:"preference-help",class:"subtext","{label.routing_help}"}
       div{class:"tabs preferences",role:"group","aria-labelledby":"preference-label","aria-describedby":"preference-help",
        for choice in [Preference::Cheapest,Preference::Stable,Preference::Quality]{
           button{"aria-pressed":(current==Some(choice)).to_string(),disabled:state.waiting||current.is_none()||current==Some(choice),
            onclick:move |_|session.write().pending=Some(Change::Prefer(choice)),
             {icon(["coin","stable","gem"][index(choice)],"new-only")}
             strong{class:"choice-title",
                {r.plan(index(choice))}
                if current==Some(choice){span{"aria-hidden":"true","✓"}}
             }
             small{{[label.cheap,label.uptime,label.best][index(choice)]}}
           }
        }
       }
      }
    }
}
fn keys(mut session: Signal<Session>, r: Region, state: &Session) -> Element {
    let label = r.w;
    let page = state.api.key_page();
    let disabled = state.waiting || state.revealed.is_some();
    let empty = state.api.keys().is_empty() && state.error.is_none() && !disabled;
    rsx! {
      style{dangerous_inner_html:KEYS}
      section{class:"key-manager","aria-labelledby":"key-title",
        div{class:"table-head key-heading",
           h2{id:"key-title","{label.keys}"}
           button{id:"issue-key",class:"primary",disabled:disabled||state.identity.blocked(),onclick:move |_|session.write().pending=Some(Change::Create),"{label.create_key}"}
        }
        if matches!(state.pending,Some(Change::Create)){
            {key_confirmation(session,r,state,Change::Create)}
        }
        {identity::recovery(session,r,state)}
        if let Some(key)=state.revealed.as_deref(){
            div{class:"prompt",id:"key-once",
                p{"{label.hide_hint}"}
                code{dir:"ltr","{key}"}
                div{class:"actions",
                    SecretCopy{session,caption:label.copy,copied:label.copied,
                        manual:crate::download::text(r,"Select the key above and copy it manually.","请选中上方密钥并手动复制。")}
                    button{id:"hide-key",class:"outline",onclick:move |_|session.write().revealed=None,"{label.close}"}
                }
            }
        }
        if empty && !state.identity.blocked() && page==0 && state.pending.is_none(){
            div{class:"key-empty",
                p{{crate::download::text(r,"Create your first key to call the API from your application.","创建第一把密钥，即可在应用中调用 API。")}}
                a{class:"link",href:r.href("docs/auth"),"{label.docs} →"}
            }
        }
        for (i,info) in state.api.keys().iter().enumerate(){
           div{class:"table-head key-actions",
             details{
                summary{
                    bdi{dir:"ltr","{info.prefix}…"}
                    span{class:"key-state","data-active":(info.status=="active").to_string(),
                        {match info.status.as_str(){"active"=>label.enabled,"disabled"=>label.disabled,"revoked"=>label.revoked,_=>&info.status}}
                    }
                    bdi{class:"key-created",dir:"ltr",{usage::timestamp(info.created_at)}}
                }
                code{dir:"ltr","{info.key_id}"}
             }
             if info.status=="active"{
               div{class:"key-buttons",
                 for (disable,title) in [(true,label.disable),(false,label.revoke)]{
                   button{class:if disable{"link key-disable"}else{"link key-revoke"},disabled,
                    "aria-label":format!("{title} · {}",info.prefix),onclick:move |_|{
                      let mut data=session.write();
                      data.pending=Some(Change::Key(i,disable));data.prefix.clear();
                    },"{title}"}
                 }
               }
             }
           }
           if let Some(Change::Key(row,disable))=state.pending{
               if row==i{{key_confirmation(session,r,state,Change::Key(row,disable))}}
           }
        }
        div{class:"actions",dir:"ltr",
          if page>0{button{class:"outline","aria-label":label.previous,disabled,onclick:move |_|start(session,r,vec![Action::Keys(page-1)],None),"←"}}
          if state.api.more_keys(){button{class:"outline","aria-label":label.next,disabled,onclick:move |_|start(session,r,vec![Action::Keys(page.saturating_add(1))],None),"→"}}
        }
      }
    }
}

const KEYS: &str = r"
.key-manager{min-width:0;overflow-wrap:anywhere}
.key-manager :is(summary,button){min-height:44px;min-width:44px;white-space:normal;overflow-wrap:anywhere}
.key-manager .key-heading,.key-manager .key-buttons{display:flex;align-items:center;flex-wrap:wrap;gap:.6rem}
.key-manager .key-heading{justify-content:space-between;margin-bottom:1rem}
.key-manager .key-heading h2,.key-manager .prompt h3{margin:0}
.key-manager .prompt{margin-block:.6rem 1rem;padding:1rem}
.key-manager .prompt p{margin:.5rem 0;line-height:1.6}
.key-manager .prompt code,.key-manager .key-actions code{
  display:block;width:100%;max-width:100%;overflow-wrap:anywhere;white-space:normal;
  font:400 .94rem/1.65 var(--mono);user-select:all;padding-block:.45rem;color:var(--text)
}
.key-manager .prompt input{display:block;width:min(100%,18rem);min-height:46px;font-size:1rem;margin-top:.35rem}
.key-manager .prompt .actions{gap:.6rem;margin-block:.85rem 0;flex-wrap:wrap}
.key-manager .key-empty{padding-block:1.5rem;border-block:1px solid var(--line);line-height:1.6}
.key-manager .key-empty p{margin:0;color:var(--body)}
.key-manager .key-empty .link{display:inline-flex;align-items:center;min-height:44px}
.key-manager .key-actions summary{display:flex;flex-wrap:wrap;align-items:center;gap:.4rem .8rem}
.key-manager .key-actions summary:before{content:'›';font:1.25rem/1 var(--mono)}
.key-manager .key-actions details[open] summary:before{transform:rotate(90deg)}
.key-manager .key-actions summary bdi{font:600 .98rem/1.5 var(--mono);letter-spacing:.02em}
.key-manager .key-state{font-size:.9rem;color:var(--soft)}
.key-manager .key-state[data-active=true]{color:var(--hi)}
.key-manager .key-created{font-size:.875rem;color:var(--soft);font-variant-numeric:tabular-nums}
.key-manager .key-actions .key-buttons{gap:8px}
.key-manager .key-buttons button{padding-inline:.8rem}
.key-manager #key-confirm[data-destructive=true]{border-inline-start-color:var(--key-alert)}
.key-manager #key-confirm[data-destructive=true] .key-confirm-submit{
  background:var(--key-alert);border:1px solid var(--key-alert);color:var(--ink);text-shadow:none
}
.key-manager{--key-alert:var(--hi)}
:root[data-edition=modern] .key-manager{--key-alert:#ffb4a8}
:root[data-edition=modern][data-color=day] .key-manager{--key-alert:#a72b20}
.page .dash .key-manager .key-buttons .key-revoke{color:var(--key-alert)}
.key-manager #key-feedback{display:block;color:var(--hi);line-height:1.55;margin-block:.5rem}
.key-manager #key-feedback:empty{display:none}
@media(max-width:840px){
  .page .dash .key-manager .key-actions{display:grid;grid-template-columns:minmax(0,1fr);gap:.65rem;padding-block:.75rem}
  .key-manager .key-created{flex-basis:100%;padding-inline-start:1.5rem}
  .key-manager .key-buttons button,.key-manager .prompt .actions button{flex:1 1 5rem}
}
@media(max-width:440px){
  .key-manager .key-heading{align-items:stretch;flex-direction:column}
  .key-manager .prompt{padding:.85rem}
}
";

#[component]
fn SecretCopy(
    session: Signal<Session>,
    caption: &'static str,
    copied: &'static str,
    manual: &'static str,
) -> Element {
    let mut feedback = use_signal(|| "");
    let copy = move |_: MouseEvent| {
        feedback.set("");
        #[cfg(target_arch = "wasm32")]
        if let Some(write) = web_sys::window().and_then(|window| {
            let clipboard = window.navigator().clipboard();
            if clipboard.is_null() || clipboard.is_undefined() {
                return None;
            }
            session
                .read()
                .revealed
                .as_deref()
                .map(|key| clipboard.write_text(key))
        }) {
            spawn(async move {
                let ok = wasm_bindgen_futures::JsFuture::from(write).await.is_ok();
                feedback.set(if ok { copied } else { manual });
            });
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (session, copied);
        feedback.set(manual);
    };
    rsx! {
        button{id:"copy-key",class:"primary",onclick:copy,"{caption}"}
        span{id:"key-feedback",role:"status","{feedback}"}
    }
}
fn confirm(session: Signal<Session>, r: Region, change: Change) {
    let actions = match change {
        Change::Create => vec![Action::Issue, Action::Keys(0)],
        Change::Prefer(choice) => vec![Action::SetPreference(choice)],
        Change::Key(i, disable) => {
            let data = session.read();
            let Some(key) = data.api.keys().get(i) else {
                return;
            };
            let key_id = key.key_id.clone();
            let prefix = data.prefix.clone();
            if disable {
                vec![Action::Disable { key_id, prefix }]
            } else {
                vec![Action::Revoke { key_id, prefix }]
            }
        }
    };
    start(session, r, actions, None);
}
fn key_confirmation(
    mut session: Signal<Session>,
    r: Region,
    state: &Session,
    change: Change,
) -> Element {
    let label = r.w;
    let (title, prefix, description) = match change {
        Change::Create => (
            label.create_key,
            None,
            crate::download::text(
                r,
                "The full key is shown only once. Save it in a secure place.",
                "完整密钥只显示一次。创建后请立即妥善保存。",
            ),
        ),
        Change::Key(i, disable) => {
            let Some(key) = state.api.keys().get(i) else {
                return rsx! {};
            };
            let message = if disable {
                crate::download::text(
                    r,
                    "Applications using this key will lose access. Enter the prefix to disable it.",
                    "使用此密钥的应用将无法继续调用。输入下方前缀以禁用密钥。",
                )
            } else {
                crate::download::text(
                    r,
                    "This key will stop working permanently. Enter the prefix to revoke it.",
                    "撤销后，密钥将永久失效。输入下方前缀以撤销密钥。",
                )
            };
            (
                if disable { label.disable } else { label.revoke },
                Some(&key.prefix),
                message,
            )
        }
        Change::Prefer(_) => return rsx! {},
    };
    let disabled = state.waiting || prefix.is_some_and(|p| p != &state.prefix);
    rsx! {
      div{class:"prompt",id:"key-confirm","data-destructive":prefix.is_some().to_string(),role:"group","aria-labelledby":"confirm-title",
        h3{id:"confirm-title","{title}"}
        p{id:"confirm-help","{description}"}
        if let Some(value)=prefix{
           label{bdi{dir:"ltr","{value}"}
               input{id:"key-prefix",dir:"ltr","aria-describedby":"confirm-help",autofocus:true,
                 value:"{state.prefix}",maxlength:8,autocomplete:"off",spellcheck:false,
                 oninput:move |evt|session.write().prefix=evt.value()}
           }
        }
        div{class:"actions",
         button{class:"primary key-confirm-submit",disabled,onclick:move |_|confirm(session,r,change),"{label.confirm}"}
         button{class:"outline",onclick:move |_|{
            let mut data=session.write();
            data.pending=None;
            data.prefix.clear();
         },"{label.close}"}
        }
      }
    }
}

fn confirmation(mut session: Signal<Session>, r: Region, state: &Session) -> Element {
    let label = r.w;
    let Some(Change::Prefer(policy)) = state.pending else {
        return rsx! {};
    };
    rsx! {
      div{class:"prompt",
        h2{"{label.priority} · "{r.plan(index(policy))}}
        div{class:"actions",
         button{class:"primary",disabled:state.waiting,onclick:move |_|confirm(session,r,Change::Prefer(policy)),"{label.confirm}"}
         button{class:"outline",onclick:move |_|session.write().pending=None,"{label.close}"}
        }
      }
    }
}
fn console_shell(r: Region, route: &str) -> Element {
    let label = r.w;
    rsx! {
      section{id:"console-app",class:"page",hidden:true,
        div{class:"heading",h2{"{label.console}"}}
        div{class:"banner",
          bdi{class:"customer-name",id:"console-user"}span{role:"status"}
          button{class:"link",id:"logout",r#type:"button","{label.logout}"}
        }
        div{class:"pane",
          nav{class:"side",for (i,(slug,name)) in r.sections().into_iter().enumerate(){
            a{href:r.href(slug),"aria-current":active(route==slug),{icon(["overview","play","usage","keys","profile","models"][i],"new-only")}"{name}"}
          }}
          div{class:"dash","data-view":route.to_string(),id:"dash",
            if route=="console/keys" {
              div{class:"table-head",h2{"{label.keys}"}button{class:"primary",id:"create-key",r#type:"button","{label.create_key}"}}
              div{id:"key-list"}div{id:"key-confirm",class:"prompt",hidden:true}div{id:"key-pager",class:"actions",dir:"ltr"}
            } else if route=="console/profile" {
              h2{"{label.settings}"}
              div{class:"model-id account-id",code{id:"console-account",dir:"ltr"}}
              h2{"{label.priority}"}
              p{class:"subtext","{label.routing_help}"}
              div{class:"tabs preferences",id:"pref-list","data-cheap":r.plan(0),"data-stable":r.plan(1),"data-quality":r.plan(2)}
            } else if route=="console/play" {
              div{class:"table-head",h2{"{label.play}"}bdi{id:"play-funds"}}
              div{class:"table-head",label{"{label.model}"}div{id:"play-model"}}
              div{class:"table-head",label{r#for:"play-key","{label.key_label}"}a{class:"link",href:r.href("console/keys"),"{label.keys} →"}}
              input{r#type:"password",id:"play-key",dir:"ltr",autocomplete:"off",maxlength:97,style:"width:100%",placeholder:"{label.key_label}"}
              div{class:"table-head",label{r#for:"play-prompt","{label.message}"}}
              textarea{id:"play-prompt",dir:"auto",rows:"4",maxlength:8192,placeholder:"{label.prompt_hint}"}
              div{class:"actions",label{input{id:"billable",r#type:"checkbox"}" "{chat::charge(r)}}}
              div{class:"actions",button{class:"primary",id:"play-send",r#type:"button","{label.send}"}a{href:r.href("console/usage"),class:"link","{label.usage}"}}
              p{id:"play-status",role:"status"}
              pre{id:"play-answer",dir:"auto",style:"white-space:pre-wrap;overflow-wrap:anywhere"}
            } else {
              div{class:"table-head usage-head",h2{if route=="console"{"{label.overview}"}else{"{label.usage}"}}}
              div{class:"stats",
                div{small{"{label.funds}"}b{id:"stat-funds",dir:"ltr","—"}}
                div{small{"{label.held}"}b{id:"stat-held",dir:"ltr","—"}}
                div{small{"{label.spend}"}b{id:"stat-spend",dir:"ltr","—"}}
              }
              div{class:"records",id:"ledger"}div{id:"ledger-pager",class:"actions",dir:"ltr"}
            }
            a{class:"link refresh-view",href:r.href(route),"{label.refresh}"}
          }
        }
      }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_up_is_only_on_the_overview() {
        #[component]
        fn Statement(overview: bool, zh: bool) -> Element {
            let session = use_signal(Session::default);
            let r = REGIONS
                .iter()
                .find(|r| r.code == if zh { "zh-cn" } else { "en" })
                .unwrap();
            let state = session.read();
            statement(session, *r, &state, overview)
        }
        let render = |overview, zh| dioxus_ssr::render_element(rsx! { Statement { overview, zh } });
        let overview = render(true, false);
        assert!(overview.contains("Top up USD (min $1.00)"));
        assert!(overview.contains(r#"min="1.00""#));
        assert!(render(true, true).contains("充值 USD（最低 $1.00）"));
        assert!(!render(false, false).contains("topup"));
    }

    #[test]
    fn preferences_are_confined_to_settings() {
        #[component]
        fn CustomerPage(profile: bool) -> Element {
            let session = use_signal(Session::default);
            let st = use_signal(State::default);
            let r = REGIONS[0];
            let state = session.read();
            if profile {
                settings(st, session, r, &state)
            } else {
                chat::view(session, st, r, &state)
            }
        }
        let play = dioxus_ssr::render_element(rsx! { CustomerPage { profile: false } });
        assert!(play.contains("play-send"));
        assert!(!play.contains("max_tokens"));
        assert!(!play.contains(REGIONS[0].w.priority));
        let profile = dioxus_ssr::render_element(rsx! { CustomerPage { profile: true } });
        assert!(profile.contains(REGIONS[0].w.priority));
        assert_eq!(profile.matches("aria-pressed=").count(), 3);
    }
    #[test]
    fn key_reveal_is_separate_from_public_identifiers() {
        #[component]
        fn KeyPreview(locale: usize, reveal: bool) -> Element {
            let session = use_signal(|| Session {
                revealed: reveal.then(|| "synthetic-one-time-value".to_owned()),
                ..Session::default()
            });
            let state = session.read();
            keys(session, REGIONS[locale], &state)
        }
        for locale in [0, 1] {
            let hidden = dioxus_ssr::render_element(rsx! { KeyPreview { locale, reveal: false } });
            assert!(hidden.contains("class=\"key-empty\""));
            assert!(!hidden.contains("id=\"copy-key\""));
            assert!(!hidden.contains("synthetic-one-time-value"));
            let visible = dioxus_ssr::render_element(rsx! { KeyPreview { locale, reveal: true } });
            assert!(visible.contains(REGIONS[locale].w.hide_hint));
            assert!(visible.contains("id=\"copy-key\""));
            assert!(visible.contains("id=\"hide-key\""));
            assert_eq!(visible.matches("synthetic-one-time-value").count(), 1);
        }
    }

    #[test]
    fn revoke_requires_the_matching_public_prefix() {
        #[component]
        fn RevokePreview(prefix: String) -> Element {
            let session = use_signal(|| {
                let mut api = Client::default();
                api.request(Action::Session).unwrap();
                let customer = serde_json::json!({
                    "role":"customer","username":"abc",
                    "account":"u_12345678abcdef0012345678abcdef00","csrf":"X".repeat(43)
                });
                api.receive(200, &customer.to_string()).unwrap();
                api.request(Action::Keys(0)).unwrap();
                let metadata = serde_json::json!({
                    "keys":[{"key_id":"12345678abcdef0012345678abcdef00",
                        "prefix":"12345678","status":"active","created_at":1}],
                    "has_next":false
                });
                api.receive(200, &metadata.to_string()).unwrap();
                Session {
                    api,
                    prefix,
                    pending: Some(Change::Key(0, false)),
                    ..Session::default()
                }
            });
            let state = session.read();
            keys(session, REGIONS[1], &state)
        }
        for (prefix, blocked) in [("", true), ("12345679", true), ("12345678", false)] {
            let html =
                dioxus_ssr::render_element(rsx! { RevokePreview { prefix: prefix.to_string() } });
            assert!(html.contains("密钥将永久失效"));
            assert_eq!(html.matches("id=\"key-confirm\"").count(), 1);
            let submit = html
                .split_once("class=\"primary key-confirm-submit\"")
                .unwrap()
                .1
                .split_once('>')
                .unwrap()
                .0;
            assert_eq!(submit.contains("disabled"), blocked);
        }
    }

    #[test]
    fn display_negative_balance_without_rounding() {
        assert_eq!(signed(-1), "−$0.000000001");
        assert_eq!(signed(i64::MIN), "−$9223372036.854775808");
    }
    #[test]
    fn signed_out_console_keeps_login_links_for_visitors_without_script() {
        #[component]
        fn ConsolePage(locale: usize) -> Element {
            let st = use_signal(State::default);
            rsx! { Live { locale, route: "console".to_string(), st } }
        }
        let zh = REGIONS
            .iter()
            .position(|region| region.code == "zh-cn")
            .expect("zh-cn locale");
        let html = dioxus_ssr::render_element(rsx! { ConsolePage { locale: zh } });
        assert!(html.contains("page signed-out"));
        assert!(!html.contains("signed-out pending"));
        assert!(html.contains("href=\"/zh-cn/login/\""));
        assert!(html.contains("href=\"/zh-cn/register/\""));
        let css = include_str!("layout.rs");
        assert!(css.contains(".signed-out .actions"));
        let publish = include_str!("publish.rs");
        assert!(!publish.contains("data-auth=\\\"pending\\\""));
        assert!(publish.contains("r.href(\"login\")"));
    }
    #[test]
    fn login_and_register_resume_an_existing_customer_session() {
        let source = include_str!("live.rs");
        assert!(source.contains("if signed_in().await"));
        assert!(source.contains("enter_console(r)"));
        assert!(source.contains("Action::Session"));
        let mut client = Client::default();
        let request = client.request(Action::Session).unwrap();
        assert_eq!(request.path, "/console/v1/session");
        assert!(request.csrf.is_none());
        let body = serde_json::json!({
            "role":"customer",
            "username":"abc",
            "account":"u_12345678abcdef0012345678abcdef00",
            "csrf":"X".repeat(43)
        })
        .to_string();
        client.receive(200, &body).unwrap();
        assert_eq!(client.username(), Some("abc"));
        let mut denied = Client::default();
        denied.request(Action::Session).unwrap();
        assert_eq!(
            denied.receive(401, r#"{"error":"unauthorized"}"#),
            Err(Fault::Unauthorized)
        );
        assert!(denied.username().is_none());
        let mut login = Client::default();
        login
            .request(Action::Login {
                username: "abc".into(),
                password: "hello-world".into(),
            })
            .unwrap();
        login.receive(200, &body).unwrap();
        assert!(matches!(
            login.request(Action::Login {
                username: "abc".into(),
                password: "hello-world".into(),
            }),
            Err(Fault::Invalid)
        ));
    }
    #[test]
    fn register_conflict_tells_the_user_the_username_is_taken() {
        let mut client = Client::default();
        let request = client
            .request(Action::Register {
                username: "burncloud".into(),
                password: "hello-world".into(),
            })
            .unwrap();
        assert_eq!(
            client.receive(409, r#"{"error":"registration_conflict"}"#),
            Err(Fault::Http(409))
        );
        assert_eq!(request.path, "/console/v1/register");
        let mut taken_client = Client::default();
        taken_client
            .request(Action::Register {
                username: "burncloud".into(),
                password: "hello-world".into(),
            })
            .unwrap();
        assert_eq!(
            taken_client.receive(409, r#"{"error":"username_taken"}"#),
            Err(Fault::Http(409))
        );
        let messages = REGIONS
            .iter()
            .map(|&region| labels::username_taken(region))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(messages.len(), REGIONS.len());
        for &region in REGIONS {
            let taken = notice(Some(Fault::Http(409)), false, "register", region);
            assert_eq!(taken, labels::username_taken(region));
            assert_ne!(taken, region.w.api_error);
            assert_ne!(taken.trim(), "");
            assert_eq!(
                notice(Some(Fault::Http(409)), false, "login", region),
                region.w.api_error
            );
            assert_eq!(
                notice(Some(Fault::Http(503)), false, "register", region),
                region.w.api_error
            );
            assert_eq!(
                notice(Some(Fault::Unauthorized), false, "register", region),
                region.w.sign_error
            );
            assert_eq!(
                notice(Some(Fault::RateLimited), false, "register", region),
                region.w.retry
            );
        }
        let zh = REGIONS
            .iter()
            .position(|region| region.code == "zh-cn")
            .expect("zh-cn locale");
        assert_eq!(
            notice(Some(Fault::Http(409)), false, "register", REGIONS[zh]),
            "该用户名已被注册。请换一个用户名，或直接登录。"
        );
        assert_eq!(
            REGIONS[zh].w.api_error,
            "请求未确认。请先刷新核对结果，再决定是否重试。"
        );
        let en = REGIONS
            .iter()
            .position(|region| region.code == "en")
            .expect("en locale");
        assert_eq!(
            notice(Some(Fault::Http(409)), false, "register", REGIONS[en]),
            "This username is already registered. Choose another username or sign in."
        );
        assert_eq!(
            REGIONS[en].w.api_error,
            "Request not confirmed. Refresh to check the result before trying again."
        );
    }
    #[test]
    fn account_forms_keep_native_field_names_and_language_when_switching() {
        #[component]
        fn FormPreview(locale: usize, signup: bool) -> Element {
            let session = use_signal(Session::default);
            auth(
                session,
                REGIONS[locale],
                &State::default(),
                signup,
                "",
                false,
            )
        }
        for locale in [0, 1] {
            for signup in [true, false] {
                let html = dioxus_ssr::render_element(rsx! { FormPreview { locale, signup } });
                let (other, autocomplete, action) = if signup {
                    ("login", "new-password", "register")
                } else {
                    ("register", "current-password", "session")
                };
                assert!(html.contains(&format!("href=\"{}\"", REGIONS[locale].href(other))));
                assert!(html.contains(&format!("action=\"/console/v1/{action}\"")));
                assert!(html.contains(&format!("autocomplete=\"{autocomplete}\"")));
                assert!(html.contains("autocomplete=\"username\""));
                assert!(html.contains("for=\"username\""));
                assert!(html.contains("for=\"password\""));
                assert!(html.contains("type=\"password\""));
                assert_eq!(html.matches("type=\"submit\"").count(), 1);
                assert_eq!(html.matches("id=\"hint\"").count(), 1);
                assert_eq!(html.contains("id=\"password-help\""), signup);
            }
        }
    }

    #[test]
    fn register_conflict_prompt_is_a_visible_alert() {
        #[component]
        fn AuthPrompt(locale: usize, signup: bool) -> Element {
            let session = use_signal(Session::default);
            let region = REGIONS[locale];
            let prompt = notice(
                Some(Fault::Http(409)),
                false,
                if signup { "register" } else { "login" },
                region,
            );
            auth(session, region, &State::default(), signup, prompt, true)
        }
        let zh = REGIONS
            .iter()
            .position(|region| region.code == "zh-cn")
            .expect("zh-cn locale");
        let en = REGIONS
            .iter()
            .position(|region| region.code == "en")
            .expect("en locale");
        let html = dioxus_ssr::render_element(rsx! { AuthPrompt { locale: zh, signup: true } });
        assert!(html.contains("该用户名已被注册。请换一个用户名，或直接登录。"));
        assert!(html.find("id=\"hint\"").unwrap() < html.find("id=\"password\"").unwrap());
        assert!(html.contains("aria-describedby=\"username-help hint\""));
        assert!(html.contains("auth-error"));
        assert!(html.contains("role=\"alert\""));
        assert!(!html.contains("请求未确认。请先刷新核对结果，再决定是否重试。"));
        let html = dioxus_ssr::render_element(rsx! { AuthPrompt { locale: en, signup: true } });
        assert!(html
            .contains("This username is already registered. Choose another username or sign in."));
        assert!(html.contains("auth-error"));
        assert!(!html
            .contains("Request not confirmed. Refresh to check the result before trying again."));
        let html = dioxus_ssr::render_element(rsx! { AuthPrompt { locale: zh, signup: false } });
        assert!(html.contains("请求未确认。请先刷新核对结果，再决定是否重试。"));
        assert!(!html.contains("auth-error"));
        let css = include_str!("layout.rs");
        assert!(css.contains("#hint.auth-error"));
        assert!(css.contains("color:#ffb4a8"));
    }
}
