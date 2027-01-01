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

fn example(base: &str, id: &str, list: bool, language: usize) -> String {
    let path = if list { "models" } else { "chat/completions" };
    let url = format!("{base}/{path}");
    let body =
        serde_json::json!({"model":id,"messages":[{"role":"user","content":"Hello, BurnCloud"}]});
    let json = serde_json::to_string_pretty(&body)
        .unwrap_or_default()
        .replace(char::from(39), "\\u0027");
    let method = if list { "GET" } else { "POST" };
    match language {
        1 => {
            let data = if list {
                String::new()
            } else {
                format!(",\n    json={json}")
            };
            format!("import os\nimport requests\n\nkey = os.environ[\"BURNCLOUD_API_KEY\"]\nresponse = requests.{}(\n    \"{url}\",\n    headers={{\"Authorization\": f\"Bearer {{key}}\"}}{data},\n    timeout=60,\n)\nresponse.raise_for_status()\nprint(response.json())",method.to_lowercase())
        }
        2 => {
            let data = if list {
                String::new()
            } else {
                format!(",\n  body: JSON.stringify({json})")
            };
            format!("const key = process.env.BURNCLOUD_API_KEY;\nconst res = await fetch('{url}', {{\n  method: '{method}',\n  headers: {{\n    'Authorization': 'Bearer ' + key,\n    'Content-Type': 'application/json'\n  }}{data}\n}});\nconsole.log(await res.json());")
        }
        _ => {
            let data = if list {
                String::new()
            } else {
                format!(" \\\n  -H 'Content-Type: application/json' \\\n  -d '{json}'")
            };
            format!("curl '{url}' \\\n  -H \"Authorization: Bearer $BURNCLOUD_API_KEY\"{data}")
        }
    }
}
fn sample(mut st: Signal<State>, region: Region, view: &State, list: bool, base: &str) -> Element {
    let label = region.w;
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
         if !list{if cfg!(feature="preview"){{selector(st,region,view.account.model)}}else{{crate::market::select(st,region,view)}}}
       }
       if let Some(offer)=view.market.current(){
           p{dir:"ltr","{offer.id} · {label.price_unit}"}
           {crate::market::tariff(region,offer)}
       }
       div{class:"snippet",
         div{class:"codebar",div{class:"tabs",dir:"ltr",for (i,lang) in ["cURL","Python","Node.js"].into_iter().enumerate(){
           button{"aria-pressed":(view.language==i).to_string(),onclick:move |_|st.write().language=i,"{lang}"}
         }}{copy_button(st,label.copy,label.copied,code.clone())}}
         pre{dir:"ltr","data-sample":"0",code{"{code}"}}
         pre{dir:"ltr","data-sample":"1",hidden:true,code{{example(base,id,list,1)}}}
         pre{dir:"ltr","data-sample":"2",hidden:true,code{{example(base,id,list,2)}}}
       }
       details{summary{"{label.response}"}div{class:"snippet",div{class:"codebar","JSON"{copy_button(st,label.copy,label.copied,reply.clone())}}pre{dir:"ltr",code{"{reply}"}}}}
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
        ("409 duplicate_request", label.duplicate),
        ("429 rate_limited", label.retry),
        ("502 upstream_error", label.upstream),
        ("503 catalog_unavailable", label.reload),
    ];
    rsx! {section{class:"page",
      {heading(label.docs,"DEVELOPER MANUAL")}
      div{class:"pane",
       nav{class:"side",
           for (i,(id,n)) in region.topics().into_iter().enumerate(){
             a{href:view.market.current().map_or_else(||region.href(id),|m|crate::market::link(region,id,&m.id)),"aria-current":active(p==id),{icon(["start","keys","models","play","errors"][i],"new-only")}"{n}"}
           }
           a{href:region.href("docs/node"),{icon("start","new-only")}{crate::download::guide_title(region)}}
       }
       article{class:"doc",
         h2{"{topic}"}
         p{class:"base-label","{label.api_base}"}
         div{class:"baseurl",code{dir:"ltr","{base}"}{copy_button(st,label.copy,label.copied,base.clone())}}
         if p=="docs/errors"{div{class:"errors",for (code,hint) in errors{div{code{dir:"ltr","{code}"}p{"{hint}"}}}}}
         if p=="docs/auth"||p=="docs"{
             if cfg!(feature="preview"){p{"{label.server}"}}else{p{"{label.auth_help}"}}pre{dir:"ltr","Authorization: Bearer $BURNCLOUD_API_KEY"}
             if p=="docs/auth"{a{class:"outline",href:region.href("console/keys"),"{label.keys}"}}
         }
         if p=="docs"||p=="docs/models"{
             p{a{class:"link",href:view.market.current().map_or_else(||region.href("docs/models"),|m|crate::market::link(region,"docs/models",&m.id)),dir:"ltr","GET /v1/models"}" · {label.available}"}
         }
         if p=="docs"||p=="docs/chat"{p{"{label.chat_help}"}}
         if matches!(p,"docs"|"docs/models"|"docs/chat"){{sample(st,region,view,p=="docs/models",&base)}}
         div{class:"actions",if let Some(m)=view.market.current(){a{class:"primary",href:crate::market::link(region,"console/play",&m.id),"{label.play}"}}else if cfg!(feature="preview"){a{class:"primary",href:region.href("console/play"),"{label.play}"}}a{class:"link",href:region.href("docs/errors"),"{label.errors}"}}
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
    fn docs_examples() {
        for i in 0..3 {
            assert!(example(&endpoint(), "model-1", false, i).contains("model-1"));
            assert!(!example(&endpoint(), "model-1", true, i).contains("model-1"));
        }
    }
}
