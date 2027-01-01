use super::catalog::{dollars, Popup, Region, State, MODELS, REGIONS};
use super::ui::{
    active, brand, bridge, execute, go, icon, initial, input_button, mark, run, selector,
};
use dioxus::prelude::*;

#[component]
pub fn App(locale: usize, route: String) -> Element {
    let region = REGIONS.get(locale).copied().unwrap_or(REGIONS[0]);
    let mut st = use_signal(initial);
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
        let _locale = place();
        if !st.peek().status.is_empty() {
            st.write().status.clear();
        }
        if st.peek().modal != Popup::None {
            st.write().open(Popup::None);
        }
        if !cfg!(feature = "preview")
            && !crate::download::independent(&path)
            && path != "console/nodes"
        {
            crate::market::load(st, path);
        }
    });
    let data = st.read().clone();
    use_effect(move || {
        let state = st.read();
        bridge(
            "redraw",
            &((state.account.model * 2 + [0, 4, 5][state.plan()]) % 9).to_string(),
        );
    });
    let page = match route.as_str() {
        "" => home(st, region, &data),
        "node" => crate::download::page(st, region),
        "docs/node" => crate::download::guide(region),
        slug if !cfg!(feature = "preview")
            && (matches!(slug, "register" | "login") || slug.starts_with("console")) =>
        {
            rsx! {crate::live::Live{locale,route:route.clone(),st}}
        }
        "login" | "register" => super::console::auth(st, region, &data, route == "register"),
        slug if slug.starts_with("console") => super::console::dashboard(st, region, &data, slug),
        slug => super::public::page(st, region, &data, slug),
    };
    rsx! {
        div{class:"machine",
            div{class:"speaker","aria-hidden":"true",i{}}
            div{class:"bezel",div{class:"glass",
                a{class:"skip-content",href:"#body",{crate::download::text(region,"Skip to content","跳到主要内容")}}
                {header(st,region,&data,&route)}
                main{id:"body",tabindex:"-1",{page}
                    if route.starts_with("models") || route.starts_with("docs") || route=="pricing" {
                        aside{class:"node-access",
                            a{class:"link",href:region.href("node"),{crate::download::title(region)}}
                            if route=="models" {span{{crate::download::text(region,"Local pilot · Qwen3-4B Q4_K_M","本机试点 · Qwen3-4B Q4_K_M")}}}
                            if route=="pricing" {span{{crate::download::cost(region)}}}
                        }
                    }
                    footer{class:"site-links",dir:region.direction(),
                        nav{for (slug,name,_) in region.policies(){
                            a{class:"link",href:region.href(slug),"{name}"}
                        }}
                    }
                }
                div{id:"status","data-copy":(data.status==region.w.copied).to_string(),role:"status","aria-live":"polite","{data.status}"}
            }}
            if data.classic{{hardware(st,region,&data, false)}}
         }
        if data.modal!=Popup::None{{popup(st,region,&data,&route)}}
        if data.modal==Popup::None {
            dialog{id:"modal",class:"region-dialog","aria-labelledby":"modal-title",
                div{class:"pophead",h2{id:"modal-title","{region.w.region}"}button{"aria-label":region.w.close,"×"}}
                div{class:"popbody",{lang_list(region,&route)}}
            }
        }
    }
}
pub(super) fn tint(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let tint = if view.classic {
        region.w.tint
    } else {
        region.w.appearance
    };
    let active = if view.classic {
        !view.green
    } else {
        view.light
    };
    rsx! {
      button{id:"tint",title:tint,"aria-label":tint,"aria-pressed":active.to_string(),dir:"ltr",
        onclick:move |_|st.write().theme("tint"),
        if view.classic{"GREEN " i{} " AMBER"}else{{icon(if view.light{"moon"}else{"sun"},"")}}
      }
    }
}
fn header(mut st: Signal<State>, region: Region, view: &State, route: &str) -> Element {
    let label = region.w;
    let code = match region.code {
        "zh-cn" => "简中".to_owned(),
        "zh-tw" => "繁中".to_owned(),
        k => k.to_uppercase(),
    };
    rsx! {
    header{id:"top",
       {brand("brand",region)}
       nav{class:"nav",
          for (i,(key,n)) in region.navigation().into_iter().enumerate(){
               a{href:region.href(key),"aria-current":active(route.split('/').next()==Some(key)),if view.classic{kbd{"F{i+1}"}}"{n}"}
          }
          a{class:"node-nav",href:region.href("node"),"aria-current":active(route=="node"),"Node"}
       }
       div{class:"utilities",
           if view.db.active.is_empty() && !view.market.signed{
               a{class:"login",href:region.href("login"),"{label.login}"}
               a{class:"reg",href:region.href("register"),"{label.register}"}
           }else{a{class:"login",href:region.href("console/profile"),"{label.settings}"}}
           a{class:"console-link",href:region.href("console"),"aria-current":active(route.starts_with("console")),"{label.console}"}
           button{id:"locale","aria-expanded":(view.modal==Popup::Locale).to_string(),title:label.region,"aria-haspopup":"dialog","aria-label":format!("{} · {}",label.region,region.name),onclick:move |_|st.write().open(Popup::Locale),"{code}"}
           div{id:"shade",if !view.classic{{tint(st,region,view)}}}
           button{class:"menu","aria-label":label.menu,"aria-haspopup":"dialog","aria-expanded":(view.modal==Popup::Menu).to_string(),onclick:move |_|st.write().open(Popup::Menu),i{}}
       }
    }}
}
fn home(mut st: Signal<State>, region: Region, view: &State) -> Element {
    if !view.classic && matches!(region.code, "en" | "zh-cn") {
        return api_home(st, region, view);
    }
    let label = region.w;
    let n = view.account.model;
    let demo = cfg!(feature = "preview");
    let docs = if demo {
        region.href("docs/chat")
    } else {
        view.market.current().map_or_else(
            || region.href("docs/chat"),
            |item| crate::market::link(region, "docs/chat", &item.id),
        )
    };
    let run_text = if demo { label.run } else { label.trial };
    let move_model = move |mut s: Signal<State>, forward: bool| {
        if demo {
            s.write().model_choice(if forward { n + 1 } else { n + 9 });
        } else {
            crate::market::step(&mut s.write(), forward);
        }
    };
    rsx! {
     section{class:"hero",
      div{class:"field",
       div{class:"mast",
        div{class:"identity",
         h1{"aria-label":"BurnCloud",span{class:"word-2026","aria-hidden":"true","BurnCloud"}canvas{id:"word",width:1460,height:239}}
         p{class:"slogan","{label.slogan}"}
         div{class:"worldslot",
           ontouchstart:move |ev|st.write().start_swipe=ev.touches().first().map(|x|x.client_coordinates().x),
           ontouchend:move |ev|{
               if let Some(x)=ev.touches_changed().first().map(|p|p.client_coordinates().x){
                   let mut s=st.write();
                   if let Some(prev)=s.start_swipe.take(){
                       if (x-prev).abs()>45.0{drop(s);move_model(st,x<prev);}
                   }
               }
           },
           canvas{id:"world","data-origin":region.position,role:"img","aria-label":region.origin()}
           if !cfg!(target_arch = "wasm32") {
             script{src:"/globe.js"}
             div{class:"world-art",dangerous_inner_html:crate::globe::markup(region)}
           }
         }
        }
        div{class:"try",
         div{class:"hero-row",span{"{label.model}"}button{class:"step","aria-label":label.previous,onclick:move |_|move_model(st,false),if view.classic{"−"}else{i{class:"model-arrow"}}}
          if demo{{selector(st,region,n)}}else{{crate::market::select(st,region,view)}}
          button{class:"step","aria-label":label.next,onclick:move |_|move_model(st,true),if view.classic{"+"}else{i{class:"model-arrow next-model"}}}}
         div{class:"actions",
           button{class:"primary",disabled:!demo && view.market.current().is_none(),onclick:move |_|run(&mut st.write(),region),i{class:"play"}span{id:"runtext","{run_text}"}}
           a{href:docs,class:"link view-code",if view.classic{"[ "}else{{icon("code","new-only")}}"{label.view}" if view.classic{" ]"}}
         }
         a{class:"link node-entry",href:region.href("node"),{crate::download::title(region)}}
        }
       }
      }
      if view.classic{{command_line(st,region,view)}}else{{providers(region,view)}}
     }
    }
}
fn api_home(st: Signal<State>, r: Region, view: &State) -> Element {
    let zh = r.code == "zh-cn";
    let label = |en, cn| crate::download::text(r, en, cn);
    let to = |slug: &str| {
        view.market.current().map_or_else(
            || r.href(slug),
            |offer| crate::market::link(r, slug, &offer.id),
        )
    };
    rsx! {
        section { class: "api-home",
            div { class:"api-intro",
                div { class:"api-copy",
                    h1 {
                        if zh {
                            span { "一个 API，" } span { "调用多种模型" }
                        } else {
                            span { "One API for" } " " span { "multiple AI models" }
                        }
                    }
                    p {
                        span { {label("Compare input and output prices. ", "先比较输入和输出价格。")} }
                        span { {label("Check usage and charges by request ID.", "调用后，用请求号核对用量与费用。")} }
                    }
                    div { class:"api-start",
                        a { class:"api-primary", href:to("docs"), {label("Get started", "查看接入指南")} }
                        a { href:to("pricing"), {label("Compare models and pricing", "比较模型与价格")} }
                    }
                    a { class:"link node-entry", href:r.href("node"),
                        {label("Run locally on Windows with Node", "在 Windows 上本地运行？查看 Node")}
                        span { "aria-hidden":"true", " →" }
                    }
                }
                div { class:"api-globe",
                    canvas { id:"world", "data-inset":"true", "data-origin":r.position,role:"img","aria-label":r.origin() }
                    if !cfg!(target_arch = "wasm32") {
                        script { src:"/globe.js" }
                        div { class:"world-art",dangerous_inner_html:crate::globe::markup(r) }
                    }
                }
            }
            {home_offer(st,r,view)}
            {providers(r,view)}
        }
    }
}

fn home_offer(mut st: Signal<State>, r: Region, view: &State) -> Element {
    let w = r.w;
    let model = view.market.current();
    let demo = cfg!(feature = "preview");
    let example = model.map_or_else(
        || r.href("docs/chat"),
        |offer| crate::market::link(r, "docs/chat", &offer.id),
    );
    let prompt = if view.market.error {
        w.reload
    } else if view.market.offers.is_none() {
        crate::download::text(
            r,
            "Browse models and check availability.",
            "查看可用模型和参考价。",
        )
    } else if view.market.offers.as_ref().is_some_and(Vec::is_empty) {
        w.catalog_request
    } else {
        w.missing
    };
    rsx! {
        div { class:"api-offer",
            if model.is_some() || demo {
                div { class:"api-picker",
                    a { class:"link",href:r.href("models"),"{w.models} →" }
                    if demo { {selector(st,r,view.account.model)} }
                    else { {crate::market::select(st,r,view)} }
                }
                if let Some(offer) = model {
                    div { class:"api-rates",
                        small { "{w.rate}" }
                        {crate::market::tariff(r,offer)}
                    }
                }
                div { class:"api-tests",
                    a { class:"link view-code",href:example, {icon("code","new-only")} "{w.view}" }
                    button { class:"outline",onclick:move |_|run(&mut st.write(),r),
                        span { id:"runtext", if demo { "{w.run}" } else { "{w.trial}" } }
                    }
                }
            } else {
                a { class:"link", href:r.href("models"), "{w.models} →" }
                p { id:"catalog-status", role:"status", "{prompt}" }
                if view.market.error {
                    button { class:"outline", onclick:move |_|crate::market::load(st,String::new()), "{w.refresh}" }
                }
                a { class:"link view-code",href:example,"{w.view}" }
            }
        }
    }
}

fn command_line(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let run_text = if cfg!(feature = "preview") {
        label.run
    } else {
        label.trial
    };
    rsx! {
       div{class:"cmd",id:"cmd",dir:"ltr",role:"group",
       span{">"}
       label{class:"terminal-input",
           span{class:"mirror","aria-hidden":"true","{view.command}"}
           input{id:"command",value:"{view.command}","aria-label":format!("{} · {}",label.classic,label.hint),autocomplete:"off",autocapitalize:"off",spellcheck:false,maxlength:328,onkeydown:move|e|if e.key()==Key::Enter{e.prevent_default();execute(&mut st.write(),region);},oninput:move |e|st.write().command=e.value()}
       }
       {input_button(st,"help","HELP",Popup::Help)}
       button{r#type:"submit",onclick:move |_|execute(&mut st.write(),region),"aria-label":run_text,span{class:"long","ENTER"}span{class:"short","↵"}}
      }
    }
}

fn providers(region: Region, view: &State) -> Element {
    let mut seen = std::collections::BTreeSet::new();
    let items = MODELS
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            (cfg!(feature = "preview")
                || view
                    .market
                    .offers
                    .iter()
                    .flatten()
                    .any(|offer| offer.id == m.id))
                && seen.insert(m.provider)
        })
        .take(6)
        .collect::<Vec<_>>();
    if items.is_empty() {
        return if view.market.offers.is_none() && !view.market.error {
            rsx! {div{class:"providers","aria-hidden":"true"}}
        } else {
            rsx! {}
        };
    }
    rsx! {nav{class:"providers",dir:"ltr","aria-label":region.w.models,
        for (i,m) in items{
            a{href:region.href(&m.slug()),title:m.name,{mark(i)}span{"{m.provider}"}}
        }
    }}
}

pub(super) fn hardware(st: Signal<State>, r: Region, view: &State, ops: bool) -> Element {
    rsx! {
        footer{dir:"ltr",
            if !ops{{brand("plate",r)}}
            div{class:"vents"}
            span{class:"serial","BC-80  /  AI ROUTER"}
            div{id:"tube",{tint(st,r,view)}}
            i{class:"light","aria-hidden":"true"}
        }
    }
}
fn lang_list(region: Region, route: &str) -> Element {
    let fallback = route.to_string();
    let model = crate::market::query("model");
    let local = crate::market::query("local").as_deref() == Some("pilot");
    rsx! {
      nav{class:"menu-list regions","aria-label":region.w.region,
         a{class:"auto",href:region.href(route),onclick:move |e|{e.prevent_default();crate::ui::automatic(&fallback);},strong{"{region.w.auto}"}}
         for m in REGIONS.iter().copied(){
          a{href:if local {m.with_query(route,"local=pilot")}else{model.as_deref().map_or_else(||m.href(route),|id|crate::market::link(m,route,id))},hreflang:m.tag,lang:m.tag,dir:m.direction(),"aria-current":active(region.code==m.code),
            onclick:move |_|{bridge("language",m.code);},
            strong{"{m.name}"}
          }
         }
      }
    }
}
fn command_list(region: Region, view: &State, route: &str) -> Element {
    let w = region.w;
    let signed = !view.db.active.is_empty() || view.market.signed;
    let account = if signed {
        vec![("console/profile", w.settings), ("console", w.console)]
    } else {
        vec![
            ("login", w.login),
            ("register", w.register),
            ("console", w.console),
        ]
    };
    let current = if signed && route == "console/profile" {
        route
    } else {
        route.split('/').next().unwrap_or_default()
    };
    rsx! {nav{class:"menu-list main-links","aria-label":w.menu,
        for (slug,name) in region.navigation().into_iter().chain([("node",crate::download::title(region))]).chain(account){
            a{href:region.href(slug),"aria-current":active(current==slug),
                if slug.is_empty(){
                    svg{class:"bc-icon new-only",view_box:"0 0 24 24",fill:"none",stroke:"currentColor",stroke_width:"1.7",stroke_linejoin:"round","aria-hidden":"true",
                        path{d:"M3 10 12 3l9 7v11h-6v-7H9v7H3Z"}
                    }
                }else{
                    {icon(match slug {"models"=>"models","pricing"=>"coin","docs"=>"start","console"=>"overview",_=>"profile"},"new-only")}
                }
                "{name}"
            }
        }
    }}
}
fn popup(mut st: Signal<State>, region: Region, view: &State, route: &str) -> Element {
    let label = region.w;
    let x = &view.receipt;
    let demo = cfg!(feature = "preview");
    let run_label = if demo { label.run } else { label.trial };
    let (title, body) = match view.modal {
        Popup::Locale => (label.region, lang_list(region, route)),
        Popup::Menu => (label.menu, command_list(region, view, route)),
        Popup::Picker => (
            label.choose,
            rsx! {div{class:"menu-list",
               for (i,m) in MODELS.iter().enumerate(){
                button{"aria-pressed":(i==view.account.model).to_string(),onclick:move |_|st.write().model_choice(i),
                span{dir:"ltr",{mark(i)}"{m.name}"}small{{region.tag_name(m.category)}}}
               }
            }},
        ),
        Popup::Help => (
            label.commands,
            rsx! {if demo{p{class:"subtext","{label.play_info}"}}div{class:"menu-list commands",
              for (cmd,label) in [("route",run_label),("models",label.models),("pricing",label.pricing),("docs",label.docs),("history",label.usage),("gpu",label.gpu),("console",label.console),("amber",label.amber),("green",label.green)]{
                button{onclick:move |_|{let mut s=st.write();s.open(Popup::None);s.command=cmd.to_string();execute(&mut s,region);},"{cmd}" small{"{label}"}}
              }
            }
            p{class:"subtext",code{dir:"ltr","modern"} " · {label.modern}"}
            if demo{code{dir:"ltr","route deepseek-v4-flash"}}
            else if let Some(offer)=view.market.current(){code{dir:"ltr","route {offer.id}"}}},
        ),
        Popup::Gpu => (
            label.gpu,
            rsx! {div{class:"gpucalc",
                for (i,label) in ["GPU",label.hours].into_iter().enumerate(){
                  label{"{label}" input{value:"{view.gpu[i]}",inputmode:"numeric",maxlength:5,oninput:move|e|st.write().gpu[i]=e.value()}}
                }
                output{dir:"ltr",{gpu_total(&view.gpu)}" · {label.gpu}"}
                {input_button(st,"primary",label.close,Popup::None)}
            }},
        ),
        Popup::Receipt => (
            label.requests,
            rsx! {
                div{class:"facts",
                   div{span{"{label.model}"}span{dir:"ltr","{MODELS[x.model].name}"}}
                   div{span{"{label.input}"}span{"{x.x}"}}
                   div{span{"{label.output}"}span{"{x.y}"}}
                   div{span{"{label.demo_cost}"}span{dir:"ltr",{dollars(x.amount())}}}
                }
                p{class:"subtext","{label.play_info}"}
                div{class:"actions",a{class:"primary",href:region.href("console/usage"),"{label.usage}"}a{class:"link",href:region.href("docs/chat"),"{label.view}"}}
            },
        ),
        Popup::ManualCopy => (
            label.copy,
            rsx! {textarea{readonly:true,dir:"ltr",value:"{view.copy}"}},
        ),
        Popup::NewKey => (label.new_key, super::console::new_key(st, region, view)),
        Popup::Clear => (
            label.clear,
            rsx! {
                p{class:"subtext","{label.demo} · {label.saved} · {label.keys} · {label.usage}"}
                div{class:"actions",{input_button(st,"outline",label.close,Popup::None)}button{class:"primary",onclick:move |_|{bridge("clear","");go(region,"");},"{label.clear}"}}
            },
        ),
        Popup::Revoke(i) => (
            label.revoke,
            rsx! {
                p{class:"subtext","{view.account.keys[i].name}"}
                div{class:"actions",{input_button(st,"outline",label.close,Popup::None)}
                    button{class:"primary",onclick:move |_|{let mut s=st.write();s.account.keys[i].value.clear();s.save();s.open(Popup::None);},"{label.revoke}"}
                }
            },
        ),
        Popup::None => return rsx! {},
    };
    let cls = if view.modal == Popup::Locale {
        "region-dialog"
    } else {
        ""
    };
    rsx! {
       dialog{id:"modal",class:cls,"aria-labelledby":"modal-title",
         onmounted:move |_|{bridge("modal","");},
         onkeydown:move |e|if e.key()==Key::Escape {e.prevent_default();st.write().open(Popup::None);},
         div{class:"pophead",h2{id:"modal-title","{title}"}button{"aria-label":label.close,onclick:move |_|st.write().open(Popup::None),"×"}}
         div{class:"popbody",{body}}
       }
    }
}
fn gpu_total(inputs: &[String; 2]) -> String {
    let [x, y] = inputs
        .each_ref()
        .map(|v| v.parse::<u32>().ok().filter(|&i| i > 0));
    x.zip(y).map_or_else(
        || "—".into(),
        |(a, b)| (u64::from(a) * u64::from(b)).to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_actions_precede_the_globe_and_need_no_catalog() {
        for (locale, &r) in REGIONS.iter().enumerate() {
            if !matches!(r.code, "en" | "zh-cn") {
                continue;
            }
            let page = dioxus_ssr::render_element(rsx! { App {locale,route:String::new()} });
            let copy = page.split_once("class=\"api-globe\"").unwrap().0;
            for slug in ["docs", "pricing", "node"] {
                assert!(copy.contains(&format!("href=\"{}\"", r.href(slug))));
            }
            if !cfg!(feature = "preview") {
                assert!(!page.contains("id=\"runtext\""));
            }
        }
    }

    #[component]
    fn Languages(locale: usize) -> Element {
        lang_list(REGIONS[locale], "docs/chat")
    }

    #[test]
    fn names_only_in_the_menu_and_coordinates_on_the_globe() {
        for (locale, region) in REGIONS.iter().enumerate() {
            let menu = dioxus_ssr::render_element(rsx! { Languages {locale} });
            assert_eq!(menu.matches("hreflang=").count(), REGIONS.len());
            assert_eq!(menu.matches("aria-current=").count(), 1);
            let names: Vec<_> = menu
                .split("<strong>")
                .skip(1)
                .map(|tail| {
                    let (label, after) = tail.split_once("</strong>").unwrap();
                    assert!(after.starts_with("</a>"));
                    label
                })
                .collect();
            assert_eq!(
                names,
                std::iter::once(region.w.auto)
                    .chain(REGIONS.iter().map(|r| r.name))
                    .collect::<Vec<_>>()
            );
            let page = dioxus_ssr::render_element(rsx! { App {locale,route:String::new()} });
            assert!(page.contains(region.position));
            assert!(!page.contains("class=\"pick\""));
            assert!(!page.contains("plan="));
        }
    }
}
