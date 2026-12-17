use super::catalog::{dollars, Popup, Region, State, MODELS, REGIONS};
use super::ui::{
    active, brand, bridge, execute, go, icon, initial, input_button, mark, plan_buttons, run,
    selector,
};
use dioxus::prelude::*;

#[component]
pub fn App(locale: usize, route: String) -> Element {
    let region = REGIONS.get(locale).copied().unwrap_or(REGIONS[0]);
    let st = use_signal(initial);
    let path = route.clone();
    use_effect(move || {
        if !cfg!(feature = "preview") {
            crate::market::load(st, path.clone());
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
                {header(st,region,&data,&route)}
                main{id:"body",{page}}
                div{id:"status",role:"status","aria-live":"polite","{data.status}"}
            }}
            footer{
                {brand("plate",region)}div{class:"vents"}
                span{class:"serial","BC-80  /  AI ROUTER"}
                div{id:"tube",if data.classic{{tint(st,region,&data)}}}
                i{class:"light","aria-hidden":"true"}
            }
        }
        if data.modal!=Popup::None{{popup(st,region,&data,&route)}}
    }
}
fn tint(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let active = if view.classic {
        !view.green
    } else {
        view.light
    };
    rsx! {
      button{id:"tint",title:region.w.tint,"aria-label":region.w.tint,"aria-pressed":active.to_string(),dir:"ltr",
        onclick:move |_|st.write().theme("tint"),
        if view.classic{"GREEN " i{} " AMBER"}else{{icon(if view.light{"moon"}else{"sun"},"")}}
      }
    }
}
fn header(mut st: Signal<State>, region: Region, view: &State, route: &str) -> Element {
    let label = region.w;
    let (action, ico) = if view.classic {
        (label.modern, "modern")
    } else {
        (label.classic, "terminal")
    };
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
               a{href:region.href(key),"aria-current":active(route.split('/').next()==Some(key)),kbd{"F{i+1}"}"{n}"}
          }
       }
       div{class:"utilities",
           if view.db.active.is_empty() && !view.market.signed{
               a{class:"login",href:region.href("login"),"{label.login}"}
               a{class:"reg",href:region.href("register"),"{label.register}"}
           }else{a{class:"login",href:region.href("console/profile"),"{label.settings}"}}
           a{class:"console-link",href:region.href("console"),"aria-current":active(route.starts_with("console")),"{label.console}"}
           button{id:"locale",title:label.region,"aria-haspopup":"dialog","aria-label":format!("{} · {}",label.region,region.name),onclick:move |_|st.write().open(Popup::Locale),"{code}"}
           div{id:"shade",if !view.classic{{tint(st,region,view)}}}
           button{id:"edition",title:action,"aria-label":action,onclick:move |_|st.write().theme("edition"),
               {icon(ico,"")}span{"{action}"}
           }
           button{class:"menu","aria-label":label.menu,onclick:move |_|st.write().open(Popup::Menu),i{}}
       }
    }}
}
fn home(mut st: Signal<State>, region: Region, view: &State) -> Element {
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
         }
        }
        div{class:"try",
         div{class:"hero-row",span{"{label.model}"}button{class:"step","aria-label":label.previous,onclick:move |_|move_model(st,false),"−"}
          if demo{{selector(st,region,n)}}else{{crate::market::select(st,region,view)}}
          button{class:"step","aria-label":label.next,onclick:move |_|move_model(st,true),"+"}}
         div{class:"tablet-head",span{"{label.route}"}span{"{label.priority}"}}
         div{class:"hero-row",span{"{label.route}"}{plan_buttons(st,region,view.plan())}}
         div{class:"actions",
           button{class:"primary",disabled:!demo && view.market.current().is_none(),onclick:move |_|run(&mut st.write(),region),i{class:"play"}span{id:"runtext","{run_text}"}}
           a{href:docs,class:"link view-code",span{class:"classic-only","[ "}{icon("code","new-only")}"{label.view}" span{class:"classic-only"," ]"}}
         }
        }
       }
      }
      div{class:"cmd",id:"cmd",dir:"ltr",role:"group",
       span{class:"classic-only",">"}{icon("prompt","new-only")}
       label{class:"terminal-input",
           span{class:"mirror","aria-hidden":"true","{view.command}"}
           input{id:"command",value:"{view.command}","aria-label":label.hint,autocomplete:"off",autocapitalize:"off",spellcheck:false,maxlength:328,onkeydown:move|e|if e.key()==Key::Enter{e.prevent_default();execute(&mut st.write(),region);},oninput:move |e|st.write().command=e.value()}
       }
       {input_button(st,"help","HELP",Popup::Help)}
       button{r#type:"submit",onclick:move |_|execute(&mut st.write(),region),"aria-label":run_text,span{class:"long","ENTER"}span{class:"short","↵"}}
      }
     }
    }
}
fn lang_list(region: Region, route: &str) -> Element {
    let fallback = route.to_string();
    rsx! {
      nav{class:"menu-list regions","aria-label":region.w.region,
         a{class:"auto",href:region.href(route),onclick:move |e|{e.prevent_default();bridge("auto",&fallback);},strong{"{region.w.auto}"}span{"◎"}}
         for m in REGIONS.iter().copied(){
          a{href:m.href(route),hreflang:m.tag,lang:m.tag,dir:m.direction(),"aria-current":active(region.code==m.code),
            onclick:move |_|{bridge("language",m.code);},
            strong{"{m.name}"}span{"{m.city} · {m.country}"}
          }
         }
      }
    }
}
fn command_list(region: Region) -> Element {
    let label = region.w;
    rsx! {div{class:"menu-list",for (slug,name) in region.navigation().into_iter().chain([("login",label.login),("register",label.register),("console",label.console)]){
       a{href:region.href(slug),"{name}"}
    }}}
}
fn popup(mut st: Signal<State>, region: Region, view: &State, route: &str) -> Element {
    let label = region.w;
    let x = &view.receipt;
    let demo = cfg!(feature = "preview");
    let run_label = if demo { label.run } else { label.trial };
    let (title, body) = match view.modal {
        Popup::Locale => (label.region, lang_list(region, route)),
        Popup::Menu => (label.menu, command_list(region)),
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
              for (cmd,label) in [("route",run_label),("models",label.models),("pricing",label.pricing),("docs",label.docs),("history",label.usage),("gpu",label.gpu),("console",label.console),("amber",label.classic),("green",label.tint),("modern",label.modern)]{
                button{onclick:move |_|{let mut s=st.write();s.open(Popup::None);s.command=cmd.to_string();execute(&mut s,region);},"{cmd}" small{"{label}"}}
              }
            }
            if demo{code{dir:"ltr","route deepseek-v4-flash --stable"}}
            else if let Some(offer)=view.market.current(){code{dir:"ltr","route {offer.id} --stable"}}},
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
                   div{span{"{label.route}"}span{{region.plan(x.plan)}}}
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
