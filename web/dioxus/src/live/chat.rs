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
    cap: Option<u32>,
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
    let can_run = site.market.current().is_some()
        && !locked
        && chat.agreed
        && !chat.prompt.trim().is_empty()
        && chat.prompt.len() <= 8192
        && (1..=4096).contains(&cap);
    let notice = match chat.status {
        Some(401 | 403) => w.unauthorized,
        Some(402) => w.balance,
        Some(404) => w.missing,
        Some(409) => w.duplicate,
        Some(429) => w.retry,
        Some(400 | 422) => w.bad,
        Some(502) => w.upstream,
        Some(_) => w.api_error,
        None => "",
    };
    rsx! {
        div{class:"table-head",h2{"{w.play}"}bdi{if let Some(amount)=state.api.available(){"{w.funds} · "{super::signed(amount)}}}}
        if let Some(held)=state.api.held(){
            p{class:"subtext",id:"play-held","{w.held} · "{crate::catalog::dollars(held)}}
        }
        div{class:"table-head",label{"{w.model}"}div{style:"max-width:100%",{market::select(st,r,&site)}}}
        if let Some(offer)=site.market.current(){
            {market::tariff(r,offer)}
            small{class:"tariff-unit","{w.price_unit}"}
        }
        div{class:"table-head",
            label{r#for:"play-key","{w.key_label}"}
            a{class:"link",href:r.href("console/keys"),"{w.keys} →"}
        }
        input{r#type:"password",id:"play-key",dir:"ltr",disabled:locked,autocomplete:"off",maxlength:97,style:"width:100%",placeholder:"{w.key_label}"}
        div{class:"table-head",
            label{r#for:"play-prompt","{w.message}"}
            label{class:"output-cap","{w.max_output}" input{dir:"ltr",id:"play-limit",r#type:"number",min:1,max:4096,value:"{cap}",disabled:locked,oninput:move|e|session.write().chat.cap=Some(e.value().parse().unwrap_or(0))}}
        }
        textarea{id:"play-prompt",dir:"auto",rows:"4",maxlength:8192,value:"{chat.prompt}",disabled:locked,placeholder:w.prompt_hint,oninput:move|e|session.write().chat.prompt=e.value()}
        div{class:"actions",
            button{class:"link",disabled:locked,onclick:move |_|session.write().chat.prompt=w.mean.into(),"{w.use_example}"}
            label{input{id:"billable",r#type:"checkbox",checked:chat.agreed,disabled:locked,onchange:move|e|session.write().chat.agreed=e.checked()} " "{charge(r)}}
        }
        div{class:"actions",
            button{class:"primary",id:"play-send",disabled:!can_run,onclick:move |_|submit(session,st),"{w.send}"}
            a{href:r.href("console/usage"),class:"link","{w.usage}"}
        }
        p{role:"status","{notice}"}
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
