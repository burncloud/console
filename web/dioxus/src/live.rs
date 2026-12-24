//! Signed-in customer pages. Only the shared Console client handles the protocol.
mod chat;
pub(crate) mod identity;
mod labels;
mod usage;
use crate::catalog::{dollars, Region, State, REGIONS};
use crate::ui::{active, bridge, go, heading, icon, now};
use burncloud_console_web::{
    client::{Action, Client, Entry, Fault, Preference, Request},
    time::{UnixMillis, UsageWindow, UtcOffset},
};
use dioxus::prelude::*;

#[derive(Default)]
struct Session {
    api: Client,
    range: Option<UsageWindow>,
    complete: bool,
    identity: identity::Identity,
    chat: chat::Chat,
    waiting: bool,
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

async fn complete(mut session: Signal<Session>, mut op: Request, ledger: bool) -> Result<(), Fault> {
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
        if let Some(window) = web_sys::window() { let _ = window.location().set_href(&url); }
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

fn start_top_up(mut session: Signal<Session>, amount: String) {
    { let mut data = session.write(); if data.waiting { return; } data.waiting = true; data.error = None; }
    spawn(async move {
        let started = session.write().api.top_up(&amount);
        let result = match started { Ok(op) => complete(session, op, false).await, Err(fault) => Err(fault) };
        let mut data = session.write();
        data.waiting = false;
        if let Err(fault) = result { data.error = Some(fault); }
    });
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
                let mut data = session.write();
                data.waiting = false;
                data.error = Some(fault);
                return;
            }
        }
        if let Some(dest) = next {
            if dest == "console" && crate::market::query("model").is_some() {
                bridge("go", &resume(r, "console/play"));
            } else {
                go(r, dest);
            }
        }
        session.write().waiting = false;
    });
}

fn load(mut session: Signal<Session>, r: Region, slug: &str) {
    let mut actions = vec![Action::Session];
    let window = session.peek().window();
    session.write().complete = false;
    let offset = usage::zone();
    let now = UnixMillis(now());
    match slug {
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
    let session = use_signal(Session::default);
    let path = route.clone();
    use_effect(move || {
        if path.starts_with("console") {
            load(session, r, &path);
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
    let prompt = match state.error {
        Some(Fault::Unauthorized | Fault::Invalid) if login => label.sign_error,
        Some(Fault::Unauthorized) => label.signin,
        Some(Fault::RateLimited) => label.retry,
        Some(_) => label.api_error,
        None if state.waiting => "…",
        None => "",
    };
    if login {
        return auth(session, r, &st.read(), route == "register", prompt);
    }
    let Some(user) = state.api.username() else {
        return rsx! {section{class:"page signed-out",
          {icon("profile","new-only")}
          {heading(label.console,"CONTROL ROOM")}
          p{role:"status",if prompt.is_empty(){"{label.description}"}else{"{prompt}"}}
          div{class:"actions",
           a{class:"primary",href:resume(r,"login"),"{label.login}"}
           a{class:"outline",href:resume(r,"register"),"{label.register}"}
          }
          a{class:"link refresh-view",href:resume(r,&route),"{label.refresh}"}
        }};
    };
    let body = match route.as_str() {
        "console/keys" => keys(session, r, &state),
        "console/profile" => settings(st, session, r, &state),
        "console/play" => chat::view(session, st, r, &state),
        _ => statement(session, r, &state, route == "console"),
    };
    rsx! {
     section{class:"page",
      {heading(label.console,"CONTROL ROOM")}
      div{class:"banner",
        bdi{class:"customer-name",{icon("profile","new-only")}"{user}"}span{role:"status","{prompt}"}
        button{class:"link",disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::Logout],Some("login")),"{label.logout}"}
      }
      div{class:"pane",
       nav{class:"side",for (i,(slug,name)) in r.sections().into_iter().enumerate(){
         a{href:r.href(slug),"aria-current":active(route==slug),{icon(["overview","play","usage","keys","profile"][i],"new-only")}"{name}"}
       }}
       div{class:"dash","data-view":route.clone(),{body}
         {confirmation(session,r,&state)}
         a{class:"link refresh-view",href:resume(r,&route),"{label.refresh}"}
       }
      }
     }
    }
}

fn resume(r: Region, dest: &str) -> String {
    if let Some(id) = crate::market::query("model") {
        crate::market::link(r, dest, &id)
    } else {
        r.href(dest)
    }
}

fn auth(session: Signal<Session>, r: Region, view: &State, signup: bool, prompt: &str) -> Element {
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
    let bytes = match r.code {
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
    };
    let disabled = !cfg!(target_arch = "wasm32") || session.read().waiting;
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
    rsx! {
      section{class:"auth",
       div{class:"auth-art",img{id:"computer",src:image,alt:"BurnCloud"}}
       div{class:"auth-panel",
        div{class:"tabs",a{href:resume(r,"login"),"aria-current":active(!signup),"{label.login}"}a{href:resume(r,"register"),"aria-current":active(signup),"{label.register}"}}
        h1{if signup{"{label.signup}"}else{"{label.signin}"}}
        div{id:"auth",role:"form",onkeydown:move|ev|if ev.key()==Key::Enter{ev.prevent_default();submit();},
          label{"{label.username}" input{id:"username",name:"username",dir:"ltr",autocomplete:"username",required:true,disabled,minlength:3,maxlength:96,placeholder:"{label.username}"}
            if signup{small{class:"field-help",dir:"ltr","3–96 · a–z A–Z 0–9 _ - @ ."}}
          }
          label{"{label.password}" input{id:"password",name:"password",dir:"ltr",autocomplete,r#type:"password",required:true,disabled,maxlength:256,placeholder:"{label.password}"}
            if signup{small{class:"field-help",bdi{"10–256 {bytes}"}}}
          }
          div{id:"hint",role:"status","{prompt}"}
          button{r#type:"button",class:"primary",disabled,onclick:move|_|submit(),if signup{"{label.register}"}else{"{label.login}"}}
        }
       }
      }
    }
}

fn signed(amount: i64) -> String {
    let sign = if amount < 0 { "−" } else { "" };
    format!("{sign}{}", dollars(amount.unsigned_abs()))
}
fn statement(session: Signal<Session>, r: Region, state: &Session, overview: bool) -> Element {
    let label = r.w;
    let api = &state.api;
    let usage = api.usage(state.window()).filter(|_| state.complete);
    let values = [
        (label.funds, api.available().map(signed)),
        (label.held, api.held().map(dollars)),
        (label.spend, usage.map(|u| dollars(u.amount))),
    ];
    rsx! {
      {usage::controls(session,r,state,overview)}
      div{class:"stats",
        for (title,total) in values{
           div{small{"{title}"}b{dir:"ltr",{total.unwrap_or_else(||"—".into())}}}
        }
      }
      if overview {
        form{id:"topup",
          label{if r.code.starts_with("zh"){"充值 USD"}else{"Top up USD"}
            input{id:"topup-amount",name:"amount",dir:"ltr",inputmode:"decimal",placeholder:"10.00",disabled:state.waiting}
          }
          button{r#type:"button",class:"primary",disabled:state.waiting,
            onclick:move |_|{ let amount = crate::ui::value("topup-amount"); if !amount.is_empty() { start_top_up(session, amount); } },
            if r.code.starts_with("zh"){"前往 Stripe 支付"}else{"Pay with Stripe"}
          }
        }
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
      div{class:"table-head",h2{"{label.recent}"}{usage::export(session,r,state)}}
      div{class:"records",
        for item in api.ledger(){
          details{
            summary{bdi{"{item.kind} · "{item.model.as_deref().unwrap_or("—")}} bdi{{dollars(item.amount)}}}
            code{dir:"ltr",style:"overflow-wrap:anywhere",{usage::timestamp(item.at)}" · {item.reference}"}
            if let Some(cache)=item.cached_input_tokens{p{"{label.cached} · {cache}"}}
            if let Some(input)=item.input_tokens{p{"{label.uncached} · {input}"}}
            if let Some(output)=item.output_tokens{p{"{label.output} · {output}"}}
          }
        }
      }
      div{class:"actions",dir:"ltr",
        if api.has_prev(){button{class:"outline",disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::PrevLedger],None),"←"}}
        if api.has_next(){button{class:"outline",disabled:state.waiting,onclick:move |_|start(session,r,vec![Action::NextLedger],None),"→"}}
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
fn settings(
    st: Signal<State>,
    mut session: Signal<Session>,
    r: Region,
    state: &Session,
) -> Element {
    let label = r.w;
    rsx! {
       h2{"{label.settings}"}
       if let Some(account) = state.api.account() {
          div{class:"model-id account-id",
            code{dir:"ltr","{account}"}
            {crate::ui::copy_button(st,label.copy,label.copied,account.to_owned())}
          }
       }
       h2{"{label.priority}"}
       p{class:"subtext","{label.routing_help}"}
       div{class:"tabs preferences",
        for choice in [Preference::Cheapest,Preference::Stable,Preference::Quality]{
           button{"aria-pressed":(state.api.preference()==Some(choice)).to_string(),disabled:state.waiting||state.api.preference().is_none()||state.api.preference()==Some(choice),
            onclick:move |_|session.write().pending=Some(Change::Prefer(choice)),
             {icon(["coin","stable","gem"][index(choice)],"new-only")}
             strong{{r.plan(index(choice))}}small{{[label.cheap,label.uptime,label.best][index(choice)]}}}
        }
       }
    }
}
fn keys(mut session: Signal<Session>, r: Region, state: &Session) -> Element {
    let label = r.w;
    let page = state.api.key_page();
    let disabled = state.waiting || state.revealed.is_some();
    rsx! {
        div{class:"table-head",h2{"{label.keys}"}
           button{class:"primary",disabled:disabled||state.identity.blocked(),onclick:move |_|session.write().pending=Some(Change::Create),"{label.create_key}"}
        }
        {identity::recovery(session,r,state)}
        if let Some(key)=state.revealed.as_deref(){
            div{class:"prompt",p{"{label.hide_hint}"}code{dir:"ltr","{key}"}
             button{class:"outline",onclick:move |_|session.write().revealed=None,"{label.close}"}}
        }
        for (i,info) in state.api.keys().iter().enumerate(){
           div{class:"table-head key-actions",
             details{summary{bdi{"{info.prefix}… · "{match info.status.as_str(){"active"=>label.enabled,"disabled"=>label.disabled,"revoked"=>label.revoked,_=>&info.status}}}}code{dir:"ltr",style:"overflow-wrap:anywhere","{info.key_id}"}p{{usage::timestamp(info.created_at)}}}
             if info.status=="active"{
               for (disable,title) in [(true,label.disable),(false,label.revoke)]{
                 button{class:"link",disabled,onclick:move |_|{
                    let mut data=session.write();
                    data.pending=Some(Change::Key(i,disable));data.prefix.clear();
                 },"{title}"}
               }
             }
           }
        }
        div{class:"actions",dir:"ltr",
          if page>0{button{class:"outline",disabled,onclick:move |_|start(session,r,vec![Action::Keys(page-1)],None),"←"}}
          if state.api.more_keys(){button{class:"outline",disabled,onclick:move |_|start(session,r,vec![Action::Keys(page.saturating_add(1))],None),"→"}}
        }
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
fn confirmation(mut session: Signal<Session>, r: Region, state: &Session) -> Element {
    let label = r.w;
    let Some(change) = state.pending else {
        return rsx! {};
    };
    let (text, prefix) = match change {
        Change::Create => (label.create_key, None),
        Change::Prefer(policy) => (r.plan(index(policy)), None),
        Change::Key(i, disable) => {
            let Some(key) = state.api.keys().get(i) else {
                return rsx! {};
            };
            (
                if disable { label.disable } else { label.revoke },
                Some(&key.prefix),
            )
        }
    };
    let disabled = state.waiting || prefix.is_some_and(|p| p != &state.prefix);
    rsx! {
      div{class:"prompt",
        h2{if matches!(change,Change::Prefer(_)){"{label.priority} · "}"{text}"}
        if let Some(value)=prefix{
           label{dir:"ltr","{value} → " input{value:"{state.prefix}",maxlength:8,autocomplete:"off",oninput:move |evt|session.write().prefix=evt.value()}}
        }
        div{class:"actions",
         button{class:"primary",disabled,onclick:move |_|confirm(session,r,change),"{label.confirm}"}
         button{class:"outline",onclick:move |_|session.write().pending=None,"{label.close}"}
        }
      }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
    fn display_negative_balance_without_rounding() {
        assert_eq!(signed(-1), "−$0.000000001");
        assert_eq!(signed(i64::MIN), "−$9223372036.854775808");
    }
}
