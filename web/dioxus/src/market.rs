//! Public offers are read at request time. Rates are integer nano-USD per million tokens.
use crate::catalog::{dollars, model_page, Region, State, MODELS};
use crate::ui::{bridge, heading, icon, mark};
use burncloud_console_web::client::Request;
use dioxus::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct Market {
    pub offers: Option<Vec<Offer>>,
    pub error: bool,
    pub signed: bool,
    pub current: usize,
    favorites: Vec<String>,
    generation: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub tiers: Vec<[u64; 3]>,
    pub processing_region: Option<String>,
}
#[derive(Deserialize)]
struct Wire {
    model: String,
    input: String,
    cached_input: String,
    output: String,
    processing_region: Option<String>,
}
#[derive(Deserialize)]
struct Reply {
    prices: Vec<Wire>,
}

fn parse(body: &str) -> Option<Vec<Offer>> {
    let data = serde_json::from_str::<Reply>(body).ok()?;
    let mut map = BTreeMap::<String, Offer>::new();
    for row in data.prices {
        if row.model.is_empty()
            || row.model.len() > 256
            || row
                .model
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return None;
        }
        let rates = [
            row.input.parse().ok()?,
            row.cached_input.parse().ok()?,
            row.output.parse().ok()?,
        ];
        if rates.contains(&0) || rates[1] > rates[0] {
            return None;
        }
        let item = map.entry(row.model.clone()).or_insert_with(|| Offer {
            id: row.model,
            tiers: Vec::new(),
            processing_region: row.processing_region.clone(),
        });
        if item.processing_region != row.processing_region
            || (item.processing_region.is_some() && !item.tiers.is_empty())
        {
            return None;
        }
        item.tiers.push(rates);
    }
    for item in map.values_mut() {
        item.tiers.sort_unstable();
        item.tiers.dedup();
    }
    Some(map.into_values().collect())
}

pub fn query(name: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()?.location().search().ok()?;
        let value = search
            .trim_start_matches('?')
            .split('&')
            .filter_map(|v| v.split_once('='))
            .find(|(k, _)| *k == name)?
            .1;
        js_sys::decode_uri_component(value).ok()?.as_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = name;
        None
    }
}
fn encode(id: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b"._-".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
pub fn link(r: Region, dest: &str, model: &str) -> String {
    r.with_query(dest, &format!("model={}", encode(model)))
}
impl Market {
    pub fn current(&self) -> Option<&Offer> {
        self.offers.as_ref()?.get(self.current)
    }
    pub fn choose(&mut self, id: &str) -> bool {
        if let Some(index) = self
            .offers
            .as_ref()
            .and_then(|v| v.iter().position(|o| o.id == id))
        {
            self.current = index;
            return true;
        }
        self.current = self.offers.as_ref().map_or(0, Vec::len);
        false
    }
    fn save_star(&mut self, id: String) {
        if self.favorites.contains(&id) {
            self.favorites.retain(|v| v != &id);
        } else {
            self.favorites.push(id);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(store) =
            web_sys::window().and_then(|w| js_sys::Reflect::get(&w, &"localStorage".into()).ok())
        {
            let _ = js_sys::Reflect::set(
                &store,
                &"bc26:stars".into(),
                &serde_json::to_string(&self.favorites)
                    .unwrap_or_default()
                    .into(),
            );
        }
    }
}
pub fn load(mut st: Signal<State>, path: String) {
    let requested = query("model").or_else(|| st.peek().market.current().map(|v| v.id.clone()));
    let generation = {
        let mut state = st.write();
        state.market.generation = state.market.generation.wrapping_add(1);
        if let Some(id) = &requested {
            state.market.choose(id);
        }
        state.market.generation
    };
    spawn(async move {
        let op = Request {
            id: 0,
            method: "GET",
            path: "/console/v1/catalog".into(),
            csrf: None,
            body: None,
        };
        let offers = match crate::live::send(op).await {
            Some((200, raw)) => parse(&raw),
            _ => None,
        };
        {
            let mut state = st.write();
            if state.market.generation != generation {
                return;
            }
            state.market.error = offers.is_none();
            state.market.offers = offers;
            #[cfg(target_arch = "wasm32")]
            if let Some(value) = web_sys::window()
                .and_then(|w| js_sys::Reflect::get(&w, &"localStorage".into()).ok())
                .and_then(|s| js_sys::Reflect::get(&s, &"bc26:stars".into()).ok())
                .and_then(|v| v.as_string())
            {
                state.market.favorites = serde_json::from_str(&value).unwrap_or_default();
            }
            if let Some(id) = requested {
                state.market.choose(&id);
            }
            state.command();
        }
        if !path.starts_with("console") {
            if let Ok(features) = crate::live::identity::features().await {
                let mut state = st.write();
                if state.market.generation == generation {
                    state.market.signed = features.signed;
                }
            }
        }
    });
}
pub fn status(r: Region, s: &State) -> &'static str {
    if s.market.offers.as_ref().is_some_and(|v| !v.is_empty()) && s.market.current().is_none() {
        r.w.missing
    } else if s.market.error || s.market.current().is_none() {
        r.w.reload
    } else {
        ""
    }
}
pub fn select(mut st: Signal<State>, r: Region, s: &State) -> Element {
    let Some(current) = s.market.current() else {
        return rsx! {span{id:"catalog-status",role:"status",{status(r,s)}}};
    };
    rsx! {
        select{class:"selectmodel",dir:"ltr","aria-label":r.w.model,value:"{current.id}",
          onchange:move |ev|{ let mut v=st.write(); v.market.choose(&ev.value()); v.command(); },
          for offer in s.market.offers.iter().flatten(){
            option{value:"{offer.id}",selected:offer.id==current.id,title:"{offer.id}",{offer.name()}}
          }
        }
    }
}
pub fn step(st: &mut State, forward: bool) {
    let len = st.market.offers.as_ref().map_or(0, Vec::len);
    if len != 0 {
        st.market.current = (st.market.current + if forward { 1 } else { len - 1 }) % len;
        st.command();
    }
}
pub fn play(st: &State, r: Region) {
    if let Some(offer) = st.market.current() {
        let url = link(r, "console/play", &offer.id);
        bridge("go", &url);
    }
}
fn range(iter: impl Iterator<Item = u64> + Clone) -> String {
    let (Some(low), Some(high)) = (iter.clone().min(), iter.max()) else {
        return "—".into();
    };
    if low == high {
        dollars(low)
    } else {
        format!("{} – {}", dollars(low), dollars(high))
    }
}
impl Offer {
    fn name(&self) -> &str {
        MODELS
            .iter()
            .find(|m| m.id == self.id)
            .map_or(self.id.as_str(), |m| m.name)
    }

    fn rate(&self, index: usize) -> String {
        range(self.tiers.iter().map(|row| row[index]))
    }
    fn estimate(&self, counts: [u64; 3]) -> Option<String> {
        let totals = self
            .tiers
            .iter()
            .map(|tier| {
                let sum = counts
                    .iter()
                    .zip(tier)
                    .map(|(&n, &p)| u128::from(n) * u128::from(p))
                    .sum::<u128>();
                u64::try_from(sum.div_ceil(1_000_000)).ok()
            })
            .collect::<Option<Vec<_>>>()?;
        Some(range(totals.into_iter()))
    }
}
pub(crate) fn tariff(r: Region, m: &Offer) -> Element {
    rsx! {
    if let Some(region)=&m.processing_region{
        p{class:"subtext",{crate::download::text(r,"BurnCloud-hosted inference · Processing region","奔云自建推理 · 处理地区")}" · " bdi{"{region}"}}
    }
    div{class:"tariff",for (i,name) in [r.w.uncached,r.w.cached,r.w.output].into_iter().enumerate(){
        span{"{name} " b{dir:"ltr",{m.rate(i)}}}
    }}}
}
fn model_identity(r: Region, i: usize) -> Element {
    let model = MODELS[i];
    rsx! {
        a{class:"link return-models",href:r.href("models"),"← {r.w.models}"}
        div{class:"model-title",{mark(i)}h1{dir:"ltr","{model.name}"}}
        div{class:"provider",bdi{"{model.provider}"}span{" · "}{r.tag_name(model.category)}}
        p{class:"subtext",{r.description(i)}}
    }
}
fn card(mut st: Signal<State>, r: Region, s: &State, m: &Offer) -> Element {
    let w = r.w;
    let known = MODELS.iter().position(|v| v.id == m.id);
    let detail = known.map_or_else(|| link(r, "models", &m.id), |i| r.href(&MODELS[i].slug()));
    let saved = s.market.favorites.contains(&m.id);
    let id = m.id.clone();
    rsx! {article{class:"model-card",
        div{class:"card-title",
          if let Some(i)=known{{mark(i)}}else{{icon("models","")}}
          div{class:"model-name",
            h2{dir:"ltr",a{href:detail.clone(),title:"{m.id}",{m.name()}}}
            if let Some(i)=known{small{bdi{"{MODELS[i].provider}"}" · "{r.tag_name(MODELS[i].category)}}}
          }
          button{class:"fav","aria-label":format!("{} · {}",w.saved,m.id),"aria-pressed":saved.to_string(),onclick:move |_|st.write().market.save_star(id.clone()),if saved{"★"}else{"☆"}}
        }
        if let Some(i)=known{
            {crate::public::model_id(st,r,&m.id)}
            p{{r.description(i)}}
        }else{
            div{class:"copy-id",span{"{w.model} ID"}{crate::ui::copy_button(st,w.copy,w.copied,m.id.clone())}}
        }
        {tariff(r,m)}
        div{class:"card-acts",
            a{class:"link",href:detail,"{w.detail}"}
            a{class:"link",href:link(r,"pricing",&m.id),"{w.estimate}"}
            a{class:"outline",href:link(r,"console/play",&m.id),"{w.trial}"}
        }
    }}
}
fn model_notice(
    st: Signal<State>,
    r: Region,
    s: &State,
    path: &str,
    title: &str,
    notice: Element,
) -> Element {
    let w = r.w;
    let detail = model_page(path);
    let route = path.to_owned();
    let pending = cfg!(target_arch = "wasm32") && s.market.offers.is_none() && !s.market.error;
    rsx! {section{class:if detail.is_some(){"page one-model"}else{"page"},id:"catalog-page",
        if let Some(i)=detail{
            {model_identity(r,i)}
            div{class:"model-id",code{dir:"ltr","{MODELS[i].id}"}}
        }else{{heading(title,"MODEL INDEX")}}
        div{class:"catalog-notice",
            if pending{
                p{id:"catalog-status",role:"status","aria-busy":"true","{w.models}…"}
            }else{
                {notice}
                if cfg!(target_arch="wasm32"){
                    button{class:"link",onclick:move |_|load(st,route.clone()),"{w.refresh}"}
                }else{
                    a{class:"link",href:r.href(path),"{w.refresh}"}
                }
            }
            a{class:"link",href:r.href("docs/models"),dir:"ltr","GET /v1/models"}
        }
    }}
}
pub fn page(mut st: Signal<State>, r: Region, s: &State, path: &str) -> Element {
    let w = r.w;
    let title = if path == "pricing" {
        w.pricing
    } else {
        w.models
    };
    let Some(items) = s.market.offers.as_ref().filter(|rows| !rows.is_empty()) else {
        let message = if s.market.error {
            w.reload
        } else {
            w.catalog_request
        };
        let notice = rsx! {p{role:"status",id:"catalog-status",
            "{message} " a{class:"link",href:r.href("contact"),"{w.contact}"}
        }};
        if path == "pricing" {
            return rsx! {section{class:"page pricing-page",id:"catalog-page",
                {heading(w.pricing,"TOKEN PRICING")}
                {notice}
                div{class:"estimator quote",
                    div{class:"calcSelect",span{"{w.model}"}span{"—"}}
                    for name in [w.uncached,w.cached,w.output]{
                        label{"{name} · Token" input{class:"qty",inputmode:"numeric",maxlength:10,dir:"ltr",disabled:true,placeholder:"—"}}
                    }
                    div{class:"estimate",small{"{w.estimate} / USD"}output{id:"estimate",dir:"ltr","—"}}
                }
                p{class:"subtext","{w.disclaimer}"}
                h2{"{w.rate}"}
                a{class:"link",href:r.href(path),"{w.refresh}"}
            }};
        }
        return model_notice(st, r, s, path, title, notice);
    };
    if path == "pricing" {
        return pricing(st, r, s, items);
    }
    if path == "models" && query("model").is_some() {
        return dynamic_detail(st, r, s.market.current());
    }
    if let Some(i) = model_page(path) {
        let model = MODELS[i];
        return rsx! {section{class:"page one-model",
          {model_identity(r,i)}
          {crate::public::model_id(st,r,model.id)}

          if let Some(m)=items.iter().find(|x|x.id==model.id){
              h2{"{w.rate}"}
              {tariff(r,m)}
              div{class:"actions",a{class:"primary",href:link(r,"console/play",&m.id),"{w.trial}"}
                a{class:"link",href:link(r,"pricing",&m.id),"{w.estimate}"}
                a{class:"link",href:link(r,"docs/chat",&m.id),"{w.view}"}}
          }else{p{"{w.missing}"}}
        }};
    }
    let term = s.term.trim().to_lowercase();
    let results = items
        .iter()
        .filter(|m| {
            let known = MODELS.iter().find(|v| v.id == m.id);
            (s.filter == 0
                || (s.filter == 5 && s.market.favorites.contains(&m.id))
                || known.is_some_and(|v| v.category == s.filter))
                && (m.id.to_lowercase().contains(&term)
                    || known.is_some_and(|v| {
                        v.provider.to_lowercase().contains(&term)
                            || v.name.to_lowercase().contains(&term)
                    }))
        })
        .collect::<Vec<_>>();
    rsx! {section{class:"page",
        {heading(w.models,"MODEL INDEX")}
        div{class:"toolbar",
         div{class:"tabs",for i in 0..6{button{"aria-pressed":(s.filter==i).to_string(),onclick:move |_|st.write().filter=i,{r.tag_name(i)}}}}
         label{class:"search",{icon("search","new-only")}input{r#type:"search",id:"search","aria-label":w.search,value:"{s.term}",maxlength:80,placeholder:w.search,oninput:move |e|st.write().term=e.value()}}
        }
        div{class:"summary",span{id:"count","aria-live":"polite","{w.list} · {results.len()}"}span{"{w.rate}"}}
        div{class:"cards",id:"results",
            if results.is_empty(){{crate::public::empty_models(st,r)}}
            for m in results{{card(st,r,s,m)}}
        }
    }}
}
fn dynamic_detail(st: Signal<State>, r: Region, current: Option<&Offer>) -> Element {
    let w = r.w;
    rsx! {section{class:"page one-model",
        a{class:"link",href:r.href("models"),"← {w.models}"}
        if let Some(m)=current {
            h1{dir:"ltr",style:"overflow-wrap:anywhere","{m.id}"}
            {crate::public::model_id(st,r,&m.id)}
            h2{"{w.price_unit}"}
            {tariff(r,m)}
            div{class:"actions",
                a{class:"primary",href:link(r,"console/play",&m.id),"{w.trial}"}
                a{class:"link",href:link(r,"pricing",&m.id),"{w.estimate}"}
                a{class:"link",href:link(r,"docs/chat",&m.id),"{w.view}"}
            }
        }else{h1{"{w.missing}"}}
    }}
}
fn pricing(mut st: Signal<State>, r: Region, s: &State, items: &[Offer]) -> Element {
    let w = r.w;
    let input = [&s.counts[0], &s.cached, &s.counts[1]].map(|v| crate::public::quantity(v));
    let invalid = input.contains(&None);
    let region = crate::download::text(r, "Processing region", "处理地区");
    let hint = crate::download::text(
        r,
        "Enter a whole number from 0 to 1,000,000,000 in each field.",
        "每项请输入 0 到 1,000,000,000 之间的整数。",
    );
    let output = match (s.market.current(), input) {
        (Some(offer), [Some(uncached), Some(cached), Some(output)]) => {
            offer.estimate([uncached, cached, output])
        }
        _ => None,
    }
    .unwrap_or_else(|| "—".into());
    rsx! {section{class:"page pricing-page",
        {heading(w.pricing,"TOKEN PRICING")}
        div{class:"estimator quote",
            div{class:"calcSelect",span{"{w.model}"}{select(st,r,s)}}
            for (i,(name,value)) in [(w.uncached,&s.counts[0]),(w.cached,&s.cached),(w.output,&s.counts[1])].into_iter().enumerate(){
                label{"{name} · Token" input{class:"qty",inputmode:"numeric",maxlength:10,dir:"ltr",autocomplete:"off","aria-invalid":input[i].is_none().to_string(),"aria-describedby":"qty-hint",value:"{value}",oninput:move |e|{
                    let mut state=st.write();
                    match i {
                        0 => state.counts[0]=e.value(),
                        1 => state.cached=e.value(),
                        _ => state.counts[1]=e.value(),
                    }
                }}}
            }
            p{id:"qty-hint",role:"status",if invalid{"{hint}"}}
            div{class:"estimate",
                small{"{w.estimate} / USD"}
                output{id:"estimate",dir:"ltr","aria-live":"polite","{output}"}
            }
            if let Some(m)=s.market.current(){
                div{class:"selected-cost",
                    div{class:"cost-key",
                        bdi{dir:"ltr","{m.id}"}
                        if let Some(place)=&m.processing_region{
                            span{"{region} · " bdi{"{place}"}}
                        }
                    }
                    span{class:"cost-unit","{w.rate}"}
                    for (n,label) in [w.uncached,w.cached,w.output].into_iter().enumerate(){
                        span{class:"cost-rate","{label}" bdi{dir:"ltr",{m.rate(n)}}}
                    }
                }
            }
        }
        p{class:"subtext","{w.disclaimer}"}
        if let Some(m)=s.market.current(){
            div{class:"actions",
                a{class:"link",href:link(r,"docs/chat",&m.id),"{w.view}"}
                a{class:"primary",href:link(r,"console/play",&m.id),"{w.trial}"}
            }
        }
        h2{"{w.rate}"}
        div{class:"price-scroll",table{class:"price-table rates",
          thead{tr{th{"{w.model}"}th{"{w.uncached}"}th{"{w.cached}"}th{"{w.output}"}}}
          tbody{for (i,m) in items.iter().enumerate(){
             tr{class:if s.market.current==i{"active"}else{""},onclick:move |_|{let mut v=st.write();v.market.current=i;v.command();},
                 td{
                     button{dir:"ltr","aria-pressed":(s.market.current==i).to_string(),"{m.id}"}
                     if let Some(place)=&m.processing_region{
                         small{"{region} · " bdi{"{place}"}}
                     }
                 }
                  for (n,label) in [w.uncached,w.cached,w.output].into_iter().enumerate(){
                      td{span{class:"rate-label","aria-hidden":"true","{label}"}bdi{dir:"ltr",{m.rate(n)}}}
                  }
             }
          }}
        }}
    }}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quote_identifies_region_and_rejects_invalid_cached_counts() {
        #[component]
        fn Quote() -> Element {
            let st = use_signal(|| {
                let mut state = State::default();
                state.market.offers = Some(vec![Offer {
                    id: "test/long-model".into(),
                    processing_region: Some("US".into()),
                    tiers: vec![[1_198_765_432, 10_000_000, 2_397_530_864]],
                }]);
                state.counts = ["1000".into(), "400".into()];
                state.cached = "1000000001".into();
                state
            });
            let html = page(st, crate::catalog::REGIONS[1], &st.read(), "pricing");
            html
        }
        let html = dioxus_ssr::render_element(rsx! { Quote {} });
        assert_eq!(html.matches("aria-invalid=\"true\"").count(), 1);
        assert!(html.contains("1,000,000,000"));
        assert!(html.contains("—</output>"));
        assert!(html.contains("处理地区"));
        assert!(html.contains("US"));
        assert_eq!(html.matches("$1.198765432").count(), 2);
        assert_eq!(html.matches("$2.397530864").count(), 2);
    }

    #[test]
    fn explicit_unknown_model_does_not_fall_back_to_a_billable_offer() {
        let mut market = Market {
            offers: Some(vec![Offer {
                id: "external".into(),
                processing_region: None,
                tiers: vec![[1, 1, 2]],
            }]),
            ..Market::default()
        };
        assert!(!market.choose("missing-local"));
        assert!(market.current().is_none());
        assert!(market.choose("external"));
        assert_eq!(market.current().unwrap().id, "external");
    }
    #[test]
    fn quote_uses_whole_channel_and_rounds_only_once() {
        let model = Offer {
            id: "example".into(),
            processing_region: None,
            tiers: vec![[1, 1, 9], [8, 2, 5]],
        };
        assert_eq!(model.estimate([1, 1, 1]), Some("$0.000000001".into()));
        assert_eq!(
            model.estimate([1_000_000, 0, 1_000_000]),
            Some("$0.00000001 – $0.000000013".into())
        );
    }
    #[test]
    fn navigating_to_a_model_does_not_set_a_preference() {
        for &r in crate::catalog::REGIONS {
            assert_eq!(
                link(r, "console/play", "m&plan=quality"),
                format!("{}?model=m%26plan%3Dquality", r.href("console/play"))
            );
        }
    }
    #[test]
    fn empty_catalog_page_keeps_one_status_and_a_refresh_link() {
        #[component]
        fn EmptyModels() -> Element {
            let st = use_signal(|| {
                let mut state = crate::catalog::State::default();
                state.market.offers = Some(Vec::new());
                state
            });
            let html = page(st, crate::catalog::REGIONS[1], &st.read(), "models");
            html
        }
        let html = dioxus_ssr::render_element(rsx! { EmptyModels {} });
        assert!(html.contains("id=\"catalog-status\""));
        assert_eq!(
            html.matches(crate::catalog::REGIONS[1].w.catalog_request)
                .count(),
            1
        );
        assert!(!html.contains(crate::catalog::REGIONS[1].w.reload));
        assert!(html.contains(crate::catalog::REGIONS[1].w.refresh));
    }
    #[test]
    fn bad_quotes_never_fall_back_to_demo() {
        assert!(
            parse(r#"{"prices":[{"model":"x","input":"2","cached_input":"3","output":"4"}]}"#)
                .is_none()
        );
        assert!(parse(r#"{"prices":[]}"#).unwrap().is_empty());
        assert_eq!(encode("a/b?v&x"), "a%2Fb%3Fv%26x");
    }
    #[test]
    fn public_detail_keeps_identity_without_quota_or_prices() {
        #[component]
        fn ModelPage() -> Element {
            let st = use_signal(State::default);
            let r = crate::catalog::REGIONS[1];
            page(st, r, &State::default(), &MODELS[0].slug())
        }
        let html = dioxus_ssr::render_element(rsx! { ModelPage {} });
        assert!(html.contains(MODELS[0].id));
        assert!(html.contains(MODELS[0].name));
        assert!(html.contains(MODELS[0].provider));
        assert!(html.contains("href=\"/zh-cn/models/\""));
        assert!(!html.contains("console/play"));
        assert!(!html.contains("class=\"tariff\""));
    }

    #[test]
    fn catalog_exposes_copy_and_model_links_or_a_reset_action() {
        #[component]
        fn CatalogTest(term: String) -> Element {
            let st = use_signal(State::default);
            let state = State {
                term,
                market: Market {
                    offers: Some(vec![Offer {
                        id: "org/long-name+preview".into(),
                        tiers: vec![[5, 1, 9]],
                        processing_region: None,
                    }]),
                    ..Market::default()
                },
                ..State::default()
            };
            page(st, crate::catalog::REGIONS[1], &state, "models")
        }
        let r = crate::catalog::REGIONS[1];
        let html = dioxus_ssr::render_element(rsx! { CatalogTest { term: "LONG" } });
        assert!(html.contains("class=\"copy-id\""));
        assert!(html.contains(r.w.copy));
        for path in ["models", "pricing", "console/play"] {
            assert!(html.contains(&format!("/zh-cn/{path}/?model=org%2Flong-name%2Bpreview")));
        }
        let empty = dioxus_ssr::render_element(rsx! { CatalogTest { term: "missing" } });
        assert!(empty.contains(r.w.empty));
        assert!(empty.contains(r.w.reset));
        assert!(!empty.contains("class=\"model-card\""));
    }
}
