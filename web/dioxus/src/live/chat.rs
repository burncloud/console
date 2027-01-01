//! Explicit, billable customer calls. Keep the one-time input outside the reactive store.
use super::{send, transact, Action, Region, Session, State};
use crate::market;
use dioxus::prelude::*;
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Chat {
    prompt: String,
    answer: Option<Completion>,
    status: Option<u16>,
    agreed: bool,
    has_key: bool,
    cap: Option<u32>,
}
impl Chat {
    fn ready(&self) -> bool {
        self.has_key
            && self.agreed
            && !self.prompt.trim().is_empty()
            && self.prompt.len() <= 8192
            && (1..=4096).contains(&self.cap.unwrap_or(256))
    }
}

#[derive(Deserialize)]
struct Completion {
    model: String,
    answer: String,
    input: u64,
    output: u64,
    request_id: String,
    finish_reason: String,
}
impl Completion {
    fn valid(&self, model: &str, cap: u32) -> bool {
        self.model == model
            && !self.answer.trim().is_empty()
            && self.input > 0
            && (1..=u64::from(cap)).contains(&self.output)
            && matches!(self.finish_reason.as_str(), "stop" | "length")
            && self.request_id.strip_prefix("bc_").is_some_and(|value| {
                matches!(value.len(), 32 | 43)
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
    }
}

#[cfg(target_arch = "wasm32")]
fn take_key() -> Option<String> {
    use wasm_bindgen::JsCast;
    let field = web_sys::window()?
        .document()?
        .get_element_by_id("play-key")?
        .dyn_into::<web_sys::HtmlInputElement>()
        .ok()?;
    let value = field.value();
    field.set_value("");
    Some(value)
}
#[cfg(not(target_arch = "wasm32"))]
fn take_key() -> Option<String> {
    None
}

fn submit(mut session: Signal<Session>, st: Signal<State>) {
    let Some(model) = st.read().market.current().map(|m| m.id.clone()) else {
        return;
    };
    let (request, cap) = {
        let mut state = session.write();
        if state.waiting
            || !state.chat.agreed
            || state.chat.prompt.trim().is_empty()
            || state.pending.is_some()
        {
            return;
        }
        let Some(key) = take_key() else {
            return;
        };
        let cap = state.chat.cap.unwrap_or(256);
        state.chat.answer = None;
        state.chat.agreed = false;
        state.chat.has_key = false;
        state.error = None;
        let Ok(req) = state
            .api
            .chat_request(&key, &model, &state.chat.prompt, cap)
        else {
            state.chat.status = Some(422);
            return;
        };
        state.waiting = true;
        state.chat.status = None;
        (req, cap)
    };
    spawn(async move {
        let reply = send(request).await;
        let answer = match reply {
            Some((200, body)) => serde_json::from_str::<Completion>(&body)
                .ok()
                .filter(|a| a.valid(&model, cap))
                .ok_or(502),
            Some((status, _)) => Err(status),
            None => Err(504),
        };
        match answer {
            Ok(value) => {
                session.write().chat.answer = Some(value);
                if let Err(err) = transact(session, Action::Balance).await {
                    let mut state = session.write();
                    if state.api.account().is_none() {
                        state.chat = Chat::default();
                    }
                    state.error = Some(err);
                }
            }
            Err(status) => session.write().chat.status = Some(status),
        }
        session.write().waiting = false;
    });
}

pub(crate) fn charge(r: Region) -> &'static str {
    match r.code {
        "zh-cn" => "我确认按实际用量从本账户扣费",
        "zh-tw" => "我確認依實際用量從本帳戶扣費",
        "ja" => "このアカウントで従量課金を承認します",
        "ko" => "이 계정에 사용량에 따른 요금을 청구하는 데 동의합니다",
        "de" => "Nutzungsabhängige Kosten für dieses Konto bestätigen",
        "es" => "Acepto el cargo por uso en esta cuenta",
        "ar" => "أوافق على احتساب التكلفة حسب الاستخدام على هذا الحساب",
        "fr" => "J’accepte la facturation de ce compte selon l’utilisation",
        "pt" => "Aceito a cobrança por uso nesta conta",
        "ru" => "Согласен на списание за фактическое использование",
        "tr" => "Bu hesaba kullanım ücreti yansıtılmasını onaylıyorum",
        "pl" => "Zgadzam się na obciążenie konta za zużycie",
        "nl" => "Ik ga akkoord met gebruikskosten voor dit account",
        "it" => "Accetto gli addebiti a consumo su questo account",
        "vi" => "Tôi đồng ý tính phí tài khoản này theo mức sử dụng",
        "bg" => "Приемам таксуване на тази сметка според потреблението",
        "fa" => "با پرداخت هزینه بر اساس مصرف از این حساب موافقم",
        _ => "Charge this account for the tokens used",
    }
}
const TRIAL: &str = r"
.dash .trial{container-type:inline-size;line-height:1.5;overflow-wrap:anywhere;font-size:1rem}
.trial .trial-header,.trial .trial-fields,.trial .trial-submit,.trial .trial-title,.trial .wallet{
  display:flex;align-items:center;flex-wrap:wrap;gap:.35rem 1rem;justify-content:space-between
}
.trial .wallet,.trial .trial-prices{color:var(--soft);font-size:.9rem;font-variant-numeric:tabular-nums}
.trial .wallet bdi{color:var(--text);font-weight:600}
.trial .trial-fields{margin:1rem 0 .5rem;align-items:flex-end;gap:.65rem 1.2rem}
.trial .trial-fields label{display:grid;gap:.35rem;min-width:0;font-size:.94rem}
.trial .trial-fields label:first-child{flex:1 1 15rem;grid-template-columns:minmax(0,1fr)}
.dash .trial .trial-fields .selectmodel,.trial #play-key,.trial #play-prompt,.dash .trial #play-limit{
  width:100%;max-width:100%;min-width:0;min-height:46px;scroll-margin:20px;font-size:1rem;line-height:1.5
}
.trial .trial-fields #catalog-status{align-content:center;min-height:46px}
.trial .trial-prices{
  border:1px solid var(--line);border-radius:10px;background:var(--control,var(--glass));padding:.75rem 1rem;margin:.85rem 0 .5rem
}
.trial .trial-prices :is(small,p){display:block;margin:0;line-height:1.5;font-size:.875rem}
.trial .trial-prices .tariff{border:0;padding:.4rem 0 0;gap:.65rem}
.trial .trial-prices .tariff b{color:var(--text);font-size:.98rem;font-weight:600;overflow-wrap:anywhere}
.trial .trial-title{min-height:44px;gap:.35rem .7rem;font-size:.94rem}
.trial #play-key-hint{display:block;font-size:.875rem;margin-top:.3rem;color:var(--soft);line-height:1.55}
.trial #play-prompt{display:block;min-height:5rem;resize:vertical}
.trial .trial-submit{margin:.85rem 0;gap:.5rem .85rem}
.trial .trial-submit label{display:flex;align-items:center;gap:.65rem;min-height:46px;cursor:pointer;flex:1 1 18rem}
.trial .trial-submit #billable{
  width:1.25rem;height:1.25rem;min-height:0;flex:none;accent-color:var(--hi);margin:0;padding:0
}
.trial :is(.link,button){display:inline-flex;align-items:center;min-width:44px;min-height:44px;white-space:normal}
.trial .trial-submit .primary{min-width:7rem;justify-content:center}
.trial .trial-notice,.trial .limit-hint{padding:.6em .9em;background:var(--panel);border-inline-start:3px solid var(--hi)}
.trial .snippet code{user-select:all;overflow-wrap:anywhere;white-space:normal}
@container (max-width:38rem){
  .trial .trial-fields label:last-child{display:flex;align-items:center;justify-content:space-between;gap:.65rem;width:100%}
  .dash .trial .trial-fields #play-limit{width:6.1rem;flex:none}
  .trial .trial-prices{padding:.75rem}
  .trial .trial-prices .tariff{grid-template-columns:minmax(0,1fr);gap:.4rem}
  .trial .trial-prices .tariff span:nth-child(n){
    display:flex;flex-direction:row;align-items:baseline;flex-wrap:wrap;gap:.12rem .6rem;text-align:start
  }
  .trial .trial-prices .tariff span b{margin-inline-start:auto;text-align:end}
  .trial .trial-submit{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:.6rem 1rem}
  .trial .trial-submit label{grid-column:1/-1}
  .trial .trial-submit .primary{min-width:0}
  .trial .trial-submit a{max-width:9rem}
}
";

fn call_notice(r: Region, status: Option<u16>) -> &'static str {
    let w = r.w;
    match status {
        Some(401 | 403) if r.code == "zh-cn" => "密钥不可用。请检查密钥状态和所属账户。",
        Some(401 | 403) if r.code == "en" => "Check the key status and the account it belongs to.",
        Some(401 | 403) => w.unauthorized,
        Some(402) => w.balance,
        Some(404) => w.missing,
        Some(409) => w.duplicate,
        Some(429) => w.retry,
        Some(400 | 422) if r.code == "zh-cn" => "请检查完整密钥、模型与消息长度。",
        Some(400 | 422) if r.code == "en" => "Check the full key, model and message length.",
        Some(400 | 422) => w.bad,
        Some(502) => w.upstream,
        Some(_) => w.api_error,
        None => "",
    }
}

pub(super) fn view(
    mut session: Signal<Session>,
    st: Signal<State>,
    r: Region,
    state: &Session,
) -> Element {
    let w = r.w;
    let site = st.read();
    let chat = &state.chat;
    let cap = chat.cap.unwrap_or(256);
    let locked = state.waiting || state.pending.is_some();
    let can_run = site.market.current().is_some() && !locked && chat.ready();
    let zh = r.code.starts_with("zh");
    let key_hint = if zh {
        "请输入本账户的 API 密钥。发送时将清空此栏。"
    } else {
        "Enter a key for this account. This field clears on send."
    };
    let notice = call_notice(r, chat.status);
    rsx! {
        style { dangerous_inner_html: TRIAL }
        section { class:"trial", "aria-labelledby":"play-heading",
            div { class:"trial-header",
                h2 { id:"play-heading", "{w.play}" }
                div { class:"wallet",
                    if let Some(amount)=state.api.available(){
                        span { "{w.funds} " bdi { dir:"ltr", {super::signed(amount)} } }
                    }
                    if let Some(held)=state.api.held(){
                        span { id:"play-held", "{w.held} " bdi { dir:"ltr", {crate::catalog::dollars(held)} } }
                    }
                }
            }
            div { class:"trial-fields",
                label { "{w.model}" {market::select(st,r,&site)} }
                label { r#for:"play-limit", "{w.max_output}"
                    input { dir:"ltr", id:"play-limit", r#type:"number", inputmode:"numeric", min:1, max:4096,
                        value:"{cap}", disabled:locked,
                        "aria-invalid":(!(1..=4096).contains(&cap)).to_string(),
                        oninput:move|e|session.write().chat.cap=Some(e.value().parse().unwrap_or(0))
                    }
                }
            }
            if !(1..=4096).contains(&cap) {
                p { class:"limit-hint", role:"alert", "{w.max_output} · 1–4096" }
            }
            if let Some(offer)=site.market.current(){
                div { class:"trial-prices",
                    small { "{w.rate}" }
                    {market::tariff(r,offer)}
                }
            }
            div { class:"trial-title",
                label { r#for:"play-key", "{w.key_label}" }
                a { class:"link", href:r.href("console/keys"), "{w.keys} →" }
            }
            input { r#type:"password", id:"play-key", dir:"ltr", disabled:locked, autocomplete:"off", maxlength:97,
                required:true, spellcheck:"false", placeholder:"{w.key_label}", "aria-describedby":"play-key-hint",
                onmounted:move |_|session.write().chat.has_key=false,
                oninput:move|ev|session.write().chat.has_key = !ev.value().trim().is_empty()
            }
            small { id:"play-key-hint", "{key_hint}" }
            div { class:"trial-title",
                label { r#for:"play-prompt", "{w.message}" }
                button { class:"link", disabled:locked,
                    onclick:move |_|session.write().chat.prompt=w.mean.into(),
                    "{w.use_example}"
                }
            }
            textarea { id:"play-prompt", dir:"auto", rows:"3", maxlength:8192, value:"{chat.prompt}",
                disabled:locked, required:true, placeholder:w.prompt_hint,
                oninput:move|e|session.write().chat.prompt=e.value()
            }
            if chat.prompt.len() > 8192 {
                p { class:"limit-hint", role:"alert",
                    if zh { "消息不能超过 8192 字节。" } else { "Use at most 8192 bytes for the message." }
                }
            }
            div { class:"trial-submit",
                label { r#for:"billable",
                    input { id:"billable", r#type:"checkbox", checked:chat.agreed, disabled:locked,
                        onchange:move|e|session.write().chat.agreed=e.checked()
                    }
                    span { {charge(r)} }
                }
                button { class:"primary", id:"play-send", disabled:!can_run,
                    onclick:move |_|submit(session,st), "{w.send}"
                    if state.waiting { "…" }
                }
                a { href:r.href("console/usage"), class:"link", "{w.usage}" }
            }
            p { class:"trial-notice", role:"status", "{notice}" }
            {result(st,r,chat)}
        }
    }
}

fn result(st: Signal<State>, r: Region, chat: &Chat) -> Element {
    let w = r.w;
    rsx! {
        if let Some(a)=&chat.answer{
            div{class:"snippet",
                div{class:"codebar",bdi{"{a.model}"}
                span{"{w.input} {a.input} · {w.output} {a.output} Token"}}
                p{style:"overflow-wrap:anywhere",
                    if r.code.starts_with("zh") {"请求号 "} else {"Request ID "}
                    code{dir:"ltr","{a.request_id}"}" "
                    {crate::ui::copy_button(st,w.copy,w.copied,a.request_id.clone())}
                }
                if a.finish_reason=="length" {
                    p{if r.code.starts_with("zh") {"已达到输出上限，答案可能不完整。"} else {"Output limit reached. The answer may be incomplete."}}
                }
                pre{id:"play-answer",dir:"auto",style:"white-space:pre-wrap;overflow-wrap:anywhere","{a.answer}"}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_readiness_needs_a_key_confirmation_and_bounded_prompt() {
        let mut chat = Chat {
            prompt: "hello".into(),
            ..Chat::default()
        };
        assert!(!chat.ready());
        chat.agreed = true;
        assert!(!chat.ready());
        chat.has_key = true;
        assert!(chat.ready());
        chat.agreed = false;
        assert!(!chat.ready());
        chat.agreed = true;
        chat.cap = Some(4097);
        assert!(!chat.ready());
        chat.cap = Some(4096);
        assert!(chat.ready());
        chat.prompt = " ".into();
        assert!(!chat.ready());
        chat.prompt = "界".repeat(2731);
        assert!(!chat.ready());
    }

    #[test]
    fn trial_requires_the_selected_model_and_a_bounded_receipt() {
        let mut receipt = Completion {
            model: "m".into(),
            answer: "56".into(),
            input: 6,
            output: 2,
            request_id: format!("bc_{}", "a".repeat(32)),
            finish_reason: "length".into(),
        };
        assert!(receipt.valid("m", 2));
        assert!(!receipt.valid("other", 2));
        assert!(!receipt.valid("m", 1));
        receipt.request_id.clear();
        assert!(!receipt.valid("m", 2));
    }
}
