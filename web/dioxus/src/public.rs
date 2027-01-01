use crate::catalog::{dollars, model_page, unit, Popup, Region, State, MODELS, PUBLIC_ORIGIN};
use crate::ui::{active, copy_button, heading, icon, input_button, mark, selector};
use dioxus::prelude::*;

pub fn page(st: Signal<State>, region: Region, view: &State, p: &str) -> Element {
    if !cfg!(feature = "preview") && (p.starts_with("models") || p == "pricing") {
        return crate::market::page(st, region, view, p);
    }
    if let Some(i) = model_page(p) {
        return detail(st, region, i);
    }
    if let Some((_, title, text)) = region.policies().into_iter().find(|item| item.0 == p) {
        return rsx! {section{class:"page policy-reader",
            {heading(title,"BurnCloud Ltd.")}
            article{class:"doc",
                if p == "contact" {
                    address{dir:"ltr",
                        strong{"BurnCloud Ltd."} br{}
                        a{class:"link",href:"mailto:main@burncloud.com","main@burncloud.com"} br{}
                        a{class:"link",href:"tel:18825086801","18825086801"}
                    }
                }
                p{"{text}"}
                if p != "contact" {
                    a{class:"link",href:region.href("contact"),"{region.w.contact}"}
                }
            }
        }};
    }
    match p {
        "models" => plaza(st, region, view),
        "pricing" => pricing(st, region, view),
        _ => docs(st, region, view, p),
    }
}
fn tariff(region: Region, i: usize) -> Element {
    let (label, m) = (region.w, MODELS[i]);
    rsx! {div{class:"tariff",span{"{label.input} " b{dir:"ltr",{unit(m.input)}}}span{"{label.output} " b{dir:"ltr",{unit(m.output)}}}}}
}
pub(crate) fn model_id(st: Signal<State>, r: Region, id: &str) -> Element {
    rsx! {div{class:"model-id",
        code{dir:"ltr","{id}"}
        {copy_button(st,r.w.copy,r.w.copied,id.to_owned())}
    }}
}
pub(crate) fn empty_models(mut st: Signal<State>, r: Region) -> Element {
    rsx! {div{class:"empty",
        p{"{r.w.empty}"}
        button{class:"link",onclick:move |_|{
            let mut state=st.write();
            state.filter=0;
            state.term.clear();
        },"{r.w.reset}"}
    }}
}
fn plaza(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let q = view.term.trim().to_lowercase();
    let list = MODELS
        .iter()
        .enumerate()
        .filter(|(i, m)| {
            (view.filter == 0
                || view.filter == m.category
                || (view.filter == 5 && view.account.stars[*i]))
                && [m.id, m.name, m.provider]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    rsx! {section{class:"page",
     {heading(label.models,"MODEL INDEX")}
     div{class:"toolbar",
       div{class:"tabs",for i in 0..6{
         button{"aria-pressed":(view.filter==i).to_string(),onclick:move |_|st.write().filter=i,{region.tag_name(i)}}
       }}
       label{class:"search",span{class:"classic-only","/"}{icon("search","new-only")}
         input{r#type:"search",id:"search",maxlength:60,placeholder:label.search,"aria-label":label.search,value:"{view.term}",oninput:move |ev|st.write().term=ev.value()}
       }
     }
     div{class:"summary",span{id:"count","aria-live":"polite","{label.models} · {list.len()}"}span{"{label.rate}"}}
     div{class:"cards",id:"results",
       if list.is_empty(){{empty_models(st,region)}}
       for i in list{{card(st,region,i,view.account.stars[i])}}
     }
    }}
}
fn card(mut st: Signal<State>, region: Region, i: usize, saved: bool) -> Element {
    let m = MODELS[i];
    let label = region.w;
    rsx! {article{class:"model-card",
       div{class:"card-title",{mark(i)}
         div{class:"model-name",h2{a{class:"link",href:region.href(&m.slug()),dir:"ltr","{m.name}"}}small{"{m.provider} · "{region.tag_name(m.category)}}}
         button{class:"fav","aria-label":format!("{} · {}",label.saved,m.name),"aria-pressed":saved.to_string(),
           onclick:move |_|{let mut s=st.write();s.account.stars[i]= !saved;s.save();},
           if saved{"★"}else{"☆"}}
       }
       {model_id(st,region,m.id)}
       p{{region.description(i)}}
       {tariff(region,i)}
       div{class:"card-acts",
         a{class:"link",href:region.href(&m.slug()),"{label.detail}"}
         {target(st,region,i,"pricing",label.estimate,"link")}
         {target(st,region,i,"console/play",label.trial,"outline")}
       }
    }}
}
fn target(
    mut st: Signal<State>,
    region: Region,
    i: usize,
    slug: &str,
    text: &str,
    cls: &str,
) -> Element {
    rsx! {a{class:cls,href:region.href(slug),onclick:move |_|st.write().model_choice(i),"{text}"}}
}
fn detail(st: Signal<State>, region: Region, i: usize) -> Element {
    let label = region.w;
    let m = MODELS[i];
    rsx! {section{class:"page one-model",
      a{class:"link return-models",href:region.href("models"),"← {label.models}"}
      article{
       div{class:"model-title",{mark(i)}h1{dir:"ltr","{m.name}"}}
       p{class:"provider","{m.provider} · "{region.tag_name(m.category)}}
       p{{region.description(i)}}
       div{class:"snippet",div{class:"codebar",b{"{label.model} ID"}{copy_button(st,label.copy,label.copied,m.id.into())}}pre{dir:"ltr",code{"{m.id}"}}}
       h2{"{label.rate}"}{tariff(region,i)}p{class:"subtext","{label.available}"}
       div{class:"actions",
         {target(st,region,i,"console/play",label.trial,"primary")}
         {target(st,region,i,"pricing",label.estimate,"link")}
         {target(st,region,i,"docs/chat",label.view,"link")}
       }
       div{class:"model-links",a{class:"link",href:region.href("pricing"),"{label.pricing}"}a{class:"link",href:region.href("docs/models"),dir:"ltr","GET /v1/models"}}
      }
    }}
}
pub(crate) fn quantity(value: &str) -> Option<u64> {
    if value.is_empty() || value.len() > 10 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|&n| n <= 1_000_000_000)
}
fn pricing(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let m = view.model();
    let (sum, formula) = match view.counts.each_ref().map(|v| quantity(v)) {
        [Some(a), Some(b)] => (
            dollars(m.fee(a, b)),
            format!(
                "{} {} + {} {}",
                label.input,
                dollars(m.fee(a, 0)),
                label.output,
                dollars(m.fee(0, b))
            ),
        ),
        _ => ("—".to_string(), "0 – 1,000,000,000".to_string()),
    };
    rsx! {section{class:"page pricing-page",
      {heading(label.pricing,"TOKEN PRICING")}
      div{class:"estimator preview-quote",
         div{class:"calcSelect",span{"{label.model}"}{selector(st,region,view.account.model)}}
         for (i,n) in [label.input,label.output].into_iter().enumerate(){
           label{"{n} · Token" input{class:"qty",inputmode:"numeric",dir:"ltr",maxlength:10,autocomplete:"off","aria-describedby":"formula",value:"{view.counts[i]}","aria-invalid":quantity(&view.counts[i]).is_none().to_string(),oninput:move |ev|st.write().counts[i]=ev.value()}}
         }
         div{class:"estimate",small{"{label.estimate} / USD"}output{id:"estimate",dir:"ltr","aria-live":"polite","{sum}"}}
         div{class:"selected-cost",
             div{class:"cost-key",bdi{dir:"ltr","{m.id}"}}
             span{class:"cost-unit","{label.rate}"}
             span{class:"cost-rate","{label.input}" bdi{dir:"ltr",{unit(m.input)}}}
             span{class:"cost-rate","{label.output}" bdi{dir:"ltr",{unit(m.output)}}}
         }
      }
      div{id:"formula",role:"status","{formula}"}p{class:"subtext","{label.disclaimer}"}
      div{class:"table-head",h2{"{label.rate}"}div{class:"actions",
         {input_button(st,"link",label.gpu,Popup::Gpu)}a{class:"link",href:region.href("docs/chat"),"{label.view}"}
      }}
      table{class:"price-table preview-rates",
        thead{tr{th{"{label.model}"}th{"{label.input}"}th{"{label.output}"}th{"{label.select}"}}}
        tbody{for (i,item) in MODELS.iter().enumerate(){
         tr{class:if view.account.model==i{"active"}else{""},onclick:move |_|st.write().model_choice(i),
            td{button{dir:"ltr","aria-pressed":(view.account.model==i).to_string(),{mark(i)}"{item.name}"}}
            td{span{class:"rate-label","aria-hidden":"true","{label.input}"}bdi{dir:"ltr",{unit(item.input)}}}
            td{span{class:"rate-label","aria-hidden":"true","{label.output}"}bdi{dir:"ltr",{unit(item.output)}}}
            td{if view.account.model==i{"{label.selected}"}else{"{label.select}"}}
         }
        }}
      }
    }}
}
fn web_origin(value: &str) -> bool {
    let Some((scheme, host)) = value.split_once("://") else {
        return false;
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
    {
        return false;
    }
    let loopback = ["localhost", "127.0.0.1", "[::1]"].into_iter().any(|name| {
        host == name
            || host
                .strip_prefix(name)
                .and_then(|s| s.strip_prefix(':'))
                .is_some_and(|port| port.parse::<u16>().is_ok_and(|v| v != 0))
    });
    scheme == "https" || (scheme == "http" && loopback)
}

fn api_base(origin: Option<&str>) -> String {
    let site = match origin {
        Some("null" | "file://" | "tauri://localhost" | "dioxus://localhost") => "http://localhost",
        None if cfg!(feature = "preview") => "http://localhost",
        Some(value) if web_origin(value) => value,
        _ => PUBLIC_ORIGIN,
    };
    format!("{site}/v1")
}

fn endpoint() -> String {
    #[cfg(target_arch = "wasm32")]
    let origin = web_sys::window().and_then(|w| w.location().origin().ok());
    #[cfg(not(target_arch = "wasm32"))]
    let origin: Option<String> = None;
    api_base(origin.as_deref())
}

const GUIDE_STYLE: &str = r"
.api-guide .doc{font-size:1rem;max-width:62rem;overflow-wrap:anywhere;line-height:1.6}
.api-guide .doc h2{font-size:clamp(1.25rem,2vw,1.55rem)}
.api-guide .doc :is(a,button,select,summary){min-height:44px;max-width:100%}
.api-guide .doc p{margin-block:.65rem;line-height:1.65}
.api-guide .doc .base-label{margin-top:1.25rem;color:var(--soft)}
.api-guide .doc .baseurl{margin:0 0 1rem;padding:.15rem .9rem;min-height:48px;gap:.2rem .5rem}
.api-guide .doc .baseurl code{font-size:.96rem;user-select:all}
.api-guide .baseurl button,.api-guide .codebar .link{min-width:44px}
.api-guide .doc .guide-steps{
  display:grid;grid-template-columns:repeat(4,minmax(0,1fr));list-style:none;max-width:none;
  padding:0;margin:1rem 0 0;gap:.5rem
}
.api-guide .guide-steps li{margin:0}
.api-guide .guide-steps a{
  display:flex;align-items:center;gap:.55rem;line-height:1.4;height:100%;padding:.65rem;
  border:1px solid var(--line);border-radius:.5rem;color:var(--text);font-size:.93rem
}
.api-guide .guide-steps a:hover{background:var(--hover);border-color:var(--hi)}
.api-guide .guide-steps b{font:600 .9rem var(--mono);color:var(--hi)}
.api-guide .doc .endpoint{margin:.9rem 0 .5rem;gap:.7rem}
.api-guide .doc .endpoint code{font-size:.96rem}
.api-guide .doc .endpoint .selectmodel{min-height:44px;max-width:100%;font-size:1rem}
.api-guide .doc .model-template,.api-guide .doc .response-note{
  padding:.6rem .9rem;background:var(--control,var(--panel));border-inline-start:3px solid var(--hi);
  max-width:none;font-size:.94rem;line-height:1.6
}
.api-guide .doc :is(.tariff,.model-caption){font-size:.92rem;color:var(--soft)}
.api-guide .doc .tariff{margin:.5rem 0 1rem;gap:.65rem}
.api-guide .doc .tariff b{color:var(--text);font-variant-numeric:tabular-nums}
.api-guide .doc .snippet,.api-guide .doc>pre{margin:.85rem 0;border-radius:.6rem;overflow:hidden}
.api-guide .doc .snippet .codebar{display:flex;flex-wrap:wrap;gap:0 .7rem;padding:.25rem .8rem}
.api-guide .doc .snippet .codebar button{min-height:44px}
.api-guide .doc .snippet .codebar .tabs{display:flex;flex-wrap:wrap;gap:.3rem}
.api-guide .doc .snippet .codebar .tabs button{padding-inline:.65rem;flex:1 1 auto}
.api-guide .doc .snippet pre,.api-guide .doc>pre{
  display:block;white-space:pre;tab-size:2;overflow:auto;overscroll-behavior-inline:contain;
  max-width:100%;padding:1rem;line-height:1.65;font-size:.93rem
}
.api-guide .doc pre code{white-space:inherit;word-break:normal;overflow-wrap:normal;font-size:inherit}
.api-guide .doc .snippet pre[hidden]{display:none}
.api-guide .doc pre:focus-visible{outline:2px solid var(--hi);outline-offset:-3px}
.api-guide .doc details{margin:.6rem 0 0;border:0;border-block-end:1px solid var(--line)}
.api-guide .doc summary{color:var(--hi);font-weight:600;cursor:pointer;min-height:44px;padding:.75rem 0}
.api-guide .doc .actions{flex-wrap:wrap;gap:.6rem 1rem}
.api-guide .doc .actions a{display:inline-flex;align-items:center}
.api-guide .doc .errors code{font-size:.9rem;overflow-wrap:anywhere}
@media(max-width:1000px){
  .api-guide .doc .guide-steps{grid-template-columns:repeat(2,minmax(0,1fr))}
}
@media(max-width:720px){
  .page.api-guide .pane .side{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.4rem}
  .page.api-guide .pane .side a:nth-child(n){grid-column:auto;min-height:44px;overflow-wrap:anywhere}
  .api-guide .doc .endpoint .selectmodel{width:100%}
  .api-guide .doc .tariff{grid-template-columns:minmax(0,1fr)}
  .api-guide .doc .tariff span:nth-child(n){flex-direction:row;align-items:baseline;justify-content:space-between;flex-wrap:wrap;gap:.2rem .6rem}
  .api-guide .doc .tariff b{margin-inline-start:auto}
  .api-guide .doc .snippet .codebar{padding:.2rem .5rem;gap:0 .35rem}
  .api-guide .doc .snippet .codebar .tabs button{padding-inline:.42rem}
  .api-guide .doc .snippet pre{padding:.8rem}
  .api-guide .doc>pre{white-space:pre-wrap;overflow-wrap:anywhere}
  .api-guide .doc .guide-steps a{font-size:.9rem;gap:.4rem}
}
@media(max-width:370px){
  .api-guide .doc .snippet .codebar .tabs{width:100%}
  .api-guide .doc .baseurl{flex-wrap:wrap}
}
";

fn doc_link(r: Region, state: &State, slug: &str) -> String {
    state.market.current().map_or_else(
        || r.href(slug),
        |offer| crate::market::link(r, slug, &offer.id),
    )
}

fn steps(r: Region, view: &State) -> Element {
    let items = [
        ("console/keys", "Create a key", "创建密钥"),
        ("models", "Pick a model", "选择模型"),
        ("docs/chat", "Send a request", "发送请求"),
        ("console/usage", "Check usage", "核对用量"),
    ];
    rsx! {
        ol{class:"guide-steps",
            for (i,(slug,en,zh)) in items.into_iter().enumerate(){
                li{a{href:doc_link(r,view,slug),b{"aria-hidden":"true","0{i+1}"}{crate::download::text(r,en,zh)}}}
            }
        }
    }
}

fn request_json(id: &str, stream: bool) -> String {
    let mut body =
        serde_json::json!({"model":id,"messages":[{"role":"user","content":"Hello, BurnCloud"}]});
    if stream {
        body["stream"] = true.into();
    }
    serde_json::to_string_pretty(&body)
        .unwrap_or_default()
        .replace(char::from(39), "\\u0027")
}

fn stream_example(base: &str, id: &str) -> String {
    let json = request_json(id, true);
    format!(
        "curl -iN '{base}/chat/completions' \\\n  -H \"Authorization: Bearer $BURNCLOUD_API_KEY\" \\\n  -H 'Content-Type: application/json' \\\n  -d '{json}'"
    )
}

fn status_example(base: &str) -> String {
    format!(
        "curl \"{base}/requests/$BURNCLOUD_REQUEST_ID\" \\\n  -H \"Authorization: Bearer $BURNCLOUD_API_KEY\""
    )
}

fn example(base: &str, id: &str, list: bool, language: usize) -> String {
    let path = if list { "models" } else { "chat/completions" };
    let url = format!("{base}/{path}");
    let json = request_json(id, false);
    let method = if list { "GET" } else { "POST" };
    match language {
        1 => {
            let data = if list {
                String::new()
            } else {
                format!(",\n    json={json}")
            };
            let trace = if list {
                ""
            } else {
                "print(response.headers.get('X-Request-ID'))\n"
            };
            format!("import os\nimport requests\n\nkey = os.environ[\"BURNCLOUD_API_KEY\"]\nresponse = requests.{}(\n    \"{url}\",\n    headers={{\"Authorization\": f\"Bearer {{key}}\"}}{data},\n    timeout=60,\n)\n{trace}response.raise_for_status()\nprint(response.json())",method.to_lowercase())
        }
        2 => {
            let data = if list {
                String::new()
            } else {
                format!(",\n  body: JSON.stringify({json})")
            };
            let trace = if list {
                ""
            } else {
                "console.log(res.headers.get('X-Request-ID'));\n"
            };
            format!("const key = process.env.BURNCLOUD_API_KEY;\nconst res = await fetch('{url}', {{\n  method: '{method}',\n  headers: {{\n    'Authorization': 'Bearer ' + key,\n    'Content-Type': 'application/json'\n  }}{data}\n}});\n{trace}console.log(await res.json());")
        }
        _ => {
            let data = if list {
                String::new()
            } else {
                format!(" \\\n  -H 'Content-Type: application/json' \\\n  -d '{json}'")
            };
            let curl = if list { "curl" } else { "curl -i" };
            format!("{curl} '{url}' \\\n  -H \"Authorization: Bearer $BURNCLOUD_API_KEY\"{data}")
        }
    }
}
fn snippet(st: Signal<State>, r: Region, kind: &str, code: &str) -> Element {
    rsx! {
        div{class:"snippet",
            div{class:"codebar",bdi{dir:"ltr","{kind}"}
                if cfg!(target_arch="wasm32"){{copy_button(st,r.w.copy,r.w.copied,code.to_owned())}}
            }
            pre{dir:"ltr","tabindex":"0",code{"{code}"}}
        }
    }
}

fn recovery(st: Signal<State>, r: Region, base: &str) -> Element {
    let msg = |en, zh| crate::download::text(r, en, zh);
    rsx! {
        details{class:"doc-recovery",
            summary{{msg("Check a request after an interruption","中断后按原请求号查账")}}
            p{{msg("Save the X-Request-ID response header. Set BURNCLOUD_REQUEST_ID to that value and use a key from the same account.","保存响应头 X-Request-ID 的值，将它设为环境变量 BURNCLOUD_REQUEST_ID。请使用同一账户的密钥查询。")}}
            {snippet(st,r,"GET · cURL",&status_example(base))}
            p{{msg("The lookup returns status only. It does not replay the answer. If the status is pending_review or unknown, check usage before sending another request.","查询只返回状态，不回放回答。若状态为 pending_review 或暂时查不到，请先核对用量，避免重复发送。")}}
            p{{msg("For deduplication, set a unique Idempotency-Key on the original POST. Reuse it only for the same request body. A duplicate can return HTTP 409.","如需防止重复提交，首次 POST 时为该请求设置唯一的 Idempotency-Key。仅在请求体完全相同时复用。重复提交可能返回 HTTP 409。")}}
            a{class:"link",href:r.href("console/usage"),"{r.w.usage} →"}
        }
    }
}

fn sample(mut st: Signal<State>, region: Region, view: &State, list: bool, base: &str) -> Element {
    let label = region.w;
    let msg = |en, zh| crate::download::text(region, en, zh);
    let id = if cfg!(feature = "preview") {
        view.model().id
    } else {
        view.market.current().map_or("MODEL_ID", |m| &m.id)
    };
    let code = example(base, id, list, view.language);
    let response = if list {
        serde_json::json!({"data":[{"id":id,"object":"model"}]})
    } else {
        serde_json::json!({"model":id,"choices":[{"message":{"role":"assistant","content":"Hello!"}}],"usage":{"prompt_tokens":12,"completion_tokens":7,"total_tokens":19}})
    };
    let reply = serde_json::to_string_pretty(&response).unwrap_or_default();
    rsx! {
       div{class:"endpoint",
         code{dir:"ltr",if list{b{"GET"}" /v1/models"}else{b{"POST"}" /v1/chat/completions"}}
         if !list{
            if cfg!(feature="preview"){{selector(st,region,view.account.model)}}
            else if view.market.current().is_some(){{crate::market::select(st,region,view)}}
            else if cfg!(target_arch="wasm32")&&view.market.error{
                button{class:"link",onclick:move |_|crate::market::load(st,"docs/chat".into()),"{label.refresh}"}
            }
         }
       }
       if !list{
           if let Some(offer)=view.market.current(){
               p{class:"model-caption",bdi{dir:"ltr","{offer.id}"}" · {label.price_unit}"}
               {crate::market::tariff(region,offer)}
           }else if !cfg!(feature="preview"){
               p{class:"model-template",role:"status",
                 {msg("Template only. Replace MODEL_ID with an available model before running the example.","当前为模板。运行示例前，请将 MODEL_ID 替换为可用模型的 ID。")}
                 " " a{class:"link",href:region.href("models"),"{label.models} →"}
               }
           }
       }
       div{class:"snippet",
         div{class:"codebar",
           if cfg!(target_arch="wasm32"){
             div{class:"tabs",dir:"ltr",for (i,lang) in ["cURL","Python","Node.js"].into_iter().enumerate(){
               button{"aria-pressed":(view.language==i).to_string(),onclick:move |_|st.write().language=i,"{lang}"}
             }}
             {copy_button(st,label.copy,label.copied,code.clone())}
           }else{"cURL"}
         }
         pre{dir:"ltr","tabindex":"0","data-sample":"0",code{"{code}"}}
       }
       if !cfg!(target_arch="wasm32"){
           for (i,lang) in [(1,"Python"),(2,"Node.js")]{
               details{summary{"{lang}"}{snippet(st,region,lang,&example(base,id,list,i))}}
           }
       }
       details{class:"doc-response",
           summary{"{label.response} · JSON"}
           p{class:"response-note",{msg("Example format only. This page has not sent a request.","以下内容仅展示响应格式。此页面未发起推理请求。")}}
           {snippet(st,region,"JSON",&reply)}
       }
       if !list{
           details{class:"doc-stream",
               summary{{msg("Streaming response · SSE","流式响应 · SSE")}}
               p{{msg("Send stream=true for server-sent events. The following cURL command prints the response headers and events as they arrive.","请求中设置 stream=true。下面的 cURL 命令会显示响应头，并逐条输出收到的事件。")}}
               {snippet(st,region,"POST · cURL",&stream_example(base,id))}
           }
       }
    }
}

fn docs(st: Signal<State>, region: Region, view: &State, p: &str) -> Element {
    let label = region.w;
    let base = endpoint();
    let topic = region
        .topics()
        .into_iter()
        .find(|(key, _)| *key == p)
        .map_or(label.quick, |x| x.1);
    let errors = [
        ("400 invalid_request_body", label.bad),
        ("401 unauthenticated", label.unauthorized),
        ("402 insufficient_balance", label.balance),
        ("404 model_not_found", label.missing),
        ("409 request_already_submitted", label.duplicate),
        ("429 rate_limited", label.retry),
        ("502 upstream_error", label.upstream),
        ("503 catalog_unavailable", label.reload),
    ];
    rsx! {section{class:"page api-guide",
      style{dangerous_inner_html:GUIDE_STYLE}
      {heading(label.docs,"DEVELOPER MANUAL")}
      div{class:"pane",
       nav{class:"side","aria-label":label.docs,
           for (i,(id,n)) in region.topics().into_iter().enumerate(){
             a{href:doc_link(region,view,id),"aria-current":active(p==id),{icon(["start","keys","models","play","errors"][i],"new-only")}"{n}"}
           }
           a{href:region.href("docs/node"),{icon("start","new-only")}{crate::download::guide_title(region)}}
       }
       article{class:"doc",
         h2{"{topic}"}
         if p=="docs"&&matches!(region.code,"en"|"zh-cn"){{steps(region,view)}}
         p{class:"base-label","{label.api_base}"}
         div{class:"baseurl",
             code{dir:"ltr","{base}"}
             if cfg!(target_arch="wasm32"){{copy_button(st,label.copy,label.copied,base.clone())}}
         }
         if p=="docs/errors"{div{class:"errors",for (code,hint) in errors{div{code{dir:"ltr","{code}"}p{"{hint}"}}}}}
         if p=="docs/auth"||p=="docs"{
             if cfg!(feature="preview"){p{"{label.server}"}}else{p{"{label.auth_help}"}}
             if p=="docs/auth"{
                 {snippet(st,region,"HTTP","Authorization: Bearer $BURNCLOUD_API_KEY")}
                 a{class:"outline",href:doc_link(region,view,"console/keys"),"{label.keys}"}
             }
         }
         if p=="docs/models"{p{"{label.available}"}}
         if p=="docs/chat"{p{"{label.chat_help}"}}
         if matches!(p,"docs"|"docs/models"|"docs/chat"){{sample(st,region,view,p=="docs/models",&base)}}
         if matches!(p,"docs"|"docs/chat"|"docs/errors"){{recovery(st,region,&base)}}
         div{class:"actions",
           if view.market.current().is_some()||cfg!(feature="preview"){
              a{class:"primary",href:doc_link(region,view,"console/play"),"{label.play}"}
           }
           if p!="docs/errors"{a{class:"link",href:doc_link(region,view,"docs/errors"),"{label.errors}"}}
           else{a{class:"link",href:doc_link(region,view,"docs/chat"),"{label.chat}"}}
         }
       }
      }
    }}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_entry() {
        for bad in ["", "-1", "+4", "1.5", "1e4", "1000000001"] {
            assert_eq!(quantity(bad), None);
        }
        assert_eq!(quantity("1000000000"), Some(1_000_000_000));
    }
    #[test]
    fn site_and_examples_use_the_same_api_origin() {
        for origin in [
            "https://www.burncloud.com",
            "https://api.customer.example:9443",
            "http://localhost:3000",
            "https://127.0.0.1:18443",
            "http://[::1]:5173",
        ] {
            let base = api_base(Some(origin));
            assert_eq!(base, format!("{origin}/v1"));
            for lang in 0..3 {
                for (list, path) in [(false, "chat/completions"), (true, "models")] {
                    let code = example(&base, "sample", list, lang);
                    assert!(code.contains(&format!("{base}/{path}")));
                }
            }
        }
        for origin in ["null", "file://", "dioxus://localhost", "tauri://localhost"] {
            assert_eq!(api_base(Some(origin)), "http://localhost/v1");
        }
        for origin in [
            "",
            "https://name@elsewhere",
            "https://example.org/path",
            "http://localhost.example.org",
            "https://host?api=elsewhere",
        ] {
            assert_eq!(api_base(Some(origin)), "https://www.burncloud.com/v1");
        }
        assert_eq!(
            endpoint(),
            if cfg!(feature = "preview") {
                "http://localhost/v1"
            } else {
                "https://www.burncloud.com/v1"
            }
        );
    }
    #[test]
    fn chat_examples_use_placeholders_and_expose_the_request_header() {
        let base = "https://api.customer.example:9443/v1";
        let id = "org/model's-v1";
        let command = stream_example(base, id);
        let (_, body_text) = command.split_once("  -d '").unwrap();
        let json = body_text.strip_suffix('\'').unwrap();
        assert!(!json.contains('\''));
        let body: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(body["stream"], true);
        assert_eq!(body["model"], id);
        assert!(command.contains("curl -iN"));
        assert!(command.contains(&format!("{base}/chat/completions")));
        assert!(command.contains("$BURNCLOUD_API_KEY"));
        let query = status_example(base);
        assert!(query.contains(&format!("{base}/requests/$BURNCLOUD_REQUEST_ID")));
        assert!(!query.contains("/chat/completions"));
        for language in 0..3 {
            let request = example(base, "org/model", false, language);
            assert!(request.contains("BURNCLOUD_API_KEY"));
            assert!(request.contains("X-Request-ID") || request.contains("curl -i"));
        }
    }

    #[test]
    fn first_run_guide_has_local_links_and_static_examples() {
        for (locale, r) in crate::catalog::REGIONS.iter().take(2).enumerate() {
            let html = dioxus_ssr::render_element(rsx! {
                crate::screen::App {locale,route:"docs".to_owned()}
            });
            for slug in ["console/keys", "models", "docs/chat", "console/usage"] {
                assert!(html.contains(&format!("href=\"{}\"", r.href(slug))));
            }
            for marker in [
                "doc-response",
                "doc-stream",
                "doc-recovery",
                "Python",
                "Node.js",
            ] {
                assert!(html.contains(marker));
            }
            if !cfg!(feature = "preview") {
                assert!(html.contains("MODEL_ID"));
                assert!(!html.contains("console/play/"));
            }
        }
    }

    #[test]
    fn docs_examples() {
        for i in 0..3 {
            assert!(example(&endpoint(), "model-1", false, i).contains("model-1"));
            assert!(!example(&endpoint(), "model-1", true, i).contains("model-1"));
        }
    }
}
