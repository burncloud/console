//! Local preview. No account credentials, API keys or emails are sent to a service.
use crate::catalog::{dollars, Call, Key as DemoKey, Popup, Region, State, MODELS, PLANS};
use crate::ui::{
    active, bridge, copy_button, go, heading, icon, input_button, now, plan_buttons, selector,
};
use dioxus::prelude::*;
use std::fmt::Write as _;

fn enter(s: &mut State, region: Region, address: String) {
    let a = s.db.accounts.entry(address.clone()).or_default();
    if a.logs.is_empty() {
        a.model = s.account.model;
        a.plan = s.account.plan;
    }
    s.db.active = address;
    s.recollect();
    s.save();
    go(region, "console");
}
fn check(s: &mut State, region: Region) {
    let address = s.email.trim().to_lowercase();
    let valid = s.otp.as_ref().is_some_and(|(email, code, expiry)| {
        !code.is_empty() && address == *email && code == s.pin.trim() && now() < *expiry
    });
    if valid {
        s.otp = None;
        enter(s, region, address);
    } else {
        s.auth_error = true;
    }
}
pub fn auth(mut st: Signal<State>, region: Region, view: &State, signup: bool) -> Element {
    let label = region.w;
    let image = if !view.classic {
        "/console-glass.svg"
    } else if view.green {
        "/terminal.svg"
    } else {
        "/terminal-amber.svg"
    };
    rsx! {
      section{class:"auth",
       div{class:"auth-art",img{id:"computer",src:image,alt:"BurnCloud"}}
       div{class:"auth-panel",
        div{class:"tabs",a{href:region.href("login"),"aria-current":active(!signup),"{label.login}"}a{href:region.href("register"),"aria-current":active(signup),"{label.register}"}}
        h1{if signup{"{label.signup}"}else{"{label.signin}"}}
        p{class:"subtext","{label.auth_note}"}
        form{id:"auth",onsubmit:move |ev|{ev.prevent_default();check(&mut st.write(),region);},
          label{"{label.email}" input{r#type:"email",dir:"ltr",id:"email",required:true,maxlength:100,autocomplete:"off",value:"{view.email}",
            oninput:move |e|{let mut s=st.write();s.email=e.value();s.otp=None;s.pin.clear();s.auth_error=false;}}}
          label{"{label.verify}" span{class:"inline",
           input{id:"pin",inputmode:"numeric",dir:"ltr",maxlength:6,pattern:"[0-9]{6}",required:true,placeholder:"000000",autocomplete:"off",value:"{view.pin}",
              oninput:move |e|st.write().pin=e.value()}
           button{class:"outline",r#type:"button",onclick:move |_|{
             if bridge("email","")!="ok"{return}
             let mut s=st.write();s.auth_error=false;
             s.otp=Some((s.email.trim().to_lowercase(),bridge("otp",""),now()+300_000));
           },"{label.get_code}"}
          }}
          div{id:"hint","aria-live":"polite",
            if view.auth_error{p{"{label.invalid}"}}
            if let Some((_,token,_))=&view.otp{
                "{label.example} " b{dir:"ltr","{token}"} " · 05:00 "
                button{r#type:"button",class:"link",onclick:move |_|{
                    let mut s=st.write();s.pin=s.otp.as_ref().map_or_else(String::new, |o| o.1.clone());
                },"{label.fill}"}
            }
          }
          button{class:"primary",r#type:"submit",if signup{"{label.signup}"}else{"{label.login}"}}
        }
        button{class:"link guest",onclick:move |_|enter(&mut st.write(),region,String::new()),"{label.guest}"}
       }
      }
    }
}
pub fn dashboard(mut st: Signal<State>, region: Region, view: &State, p: &str) -> Element {
    let label = region.w;
    let guest = view.db.active.is_empty();
    let body = match p {
        "console/usage" => usage(st, region, view),
        "console/play" => play(st, region, view),
        "console/profile" => settings(st, region, view),
        "console/keys" => keys(st, region, view),
        "console/nodes" => crate::deployment::selection(region),
        _ => overview(st, region, view),
    };
    rsx! {section{class:"page",
      {heading(label.console,"CONTROL ROOM")}
      div{class:"banner",
       span{if !guest{bdi{"{view.db.active}"}" · "} "{label.demo} · {label.free}"}
       if guest{a{class:"link",href:region.href("login"),"{label.login}"}}else{
          button{class:"link",onclick:move |_|{let mut s=st.write();s.db.active.clear();s.recollect();s.save();go(region,"login");},"{label.logout}"}
       }
      }
      div{class:"pane",
       nav{class:"side",for (i,(slug,n)) in region.sections().into_iter().enumerate(){
         a{href:region.href(slug),"aria-current":active(p==slug),{icon(["overview","play","usage","keys","profile","models"][i],"new-only")}"{n}"}
       }}
       div{class:"dash",{body}}
      }
    }}
}
fn history(mut st: Signal<State>, region: Region, list: &[&Call]) -> Element {
    let label = region.w;
    rsx! {
     if list.is_empty(){div{class:"empty",a{class:"link",href:region.href("console/play"),"{label.run}"}}}else{
     table{class:"history",
       thead{tr{th{"{label.time}"}th{"{label.model}"}th{"Token"}th{"USD"}}}
       tbody{
         for log in list.iter().copied().cloned(){
          tr{
           td{dir:"ltr",{log.day.get(5..).unwrap_or_default()}}
           td{button{class:"link",dir:"ltr",onclick:{
               let row=log.clone();
               move |_|{let mut s=st.write();s.receipt=row.clone();s.open(Popup::Receipt);}
           },"{MODELS[log.model].name}"}}
           td{dir:"ltr","{log.x+log.y}"}td{dir:"ltr",{dollars(log.amount())}}
          }
         }
       }
     }}
    }
}
fn overview(st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let days = (0..7)
        .rev()
        .map(|i| bridge("day", &i.to_string()))
        .collect::<Vec<_>>();
    let calls = view
        .account
        .logs
        .iter()
        .filter(|a| days.contains(&a.day))
        .collect::<Vec<_>>();
    let counts = days
        .iter()
        .map(|day| {
            calls
                .iter()
                .filter(|a| a.day == *day)
                .map(|a| a.x + a.y)
                .sum::<u64>()
        })
        .collect::<Vec<_>>();
    let scale = counts.iter().max().copied().unwrap_or(1).max(1);
    let items = [
        (label.requests, calls.len().to_string()),
        (label.tokens, counts.iter().sum::<u64>().to_string()),
        (
            label.demo_cost,
            dollars(calls.iter().map(|a| a.amount()).sum()),
        ),
    ];
    rsx! {
      div{class:"table-head",h2{"{label.week}"}a{class:"primary",href:region.href("console/play"),"{label.trial}"}}
      div{class:"stats",for (name,amount) in items{div{small{"{name}"}b{dir:"ltr","{amount}"}}}}
      div{class:"chart",dir:"ltr",
        for (date,n) in days.into_iter().zip(counts){
          button{title:"{date} · {n} Token",onclick:move |_|{bridge("go",&region.with_query("console/usage",&format!("day={date}")));},
           span{"{n}"}i{height:format!("{}%",n*67/scale)}small{{date.get(5..).unwrap_or_default()}}
          }
        }
      }
      div{class:"table-head",h2{"{label.recent}"}a{class:"link",href:region.href("console/usage"),"{label.all}"}}
      {history(st,region,&calls[..calls.len().min(5)])}
    }
}
fn usage(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let calls = view
        .account
        .logs
        .iter()
        .filter(|a| {
            (view.day.is_empty() || a.day == view.day)
                && (view.by_model.is_empty() || MODELS[a.model].id == view.by_model)
        })
        .collect::<Vec<_>>();
    let mut csv = String::from("date,model,preference,input_tokens,output_tokens,usd\n");
    for a in &calls {
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{}",
            a.day,
            MODELS[a.model].id,
            PLANS[a.plan],
            a.x,
            a.y,
            dollars(a.amount()).trim_start_matches('$')
        );
    }
    rsx! {
     div{class:"table-head",h2{"{label.usage}"}button{class:"link",disabled:calls.is_empty(),onclick:move |_|{bridge("csv",&csv);},"{label.csv}"}}
     div{class:"actions filter",
       select{"aria-label":label.model,value:"{view.by_model}",onchange:move |e|st.write().by_model=e.value(),
         option{value:"","{label.all}"}for m in MODELS{option{value:m.id,"{m.name}"}}
       }
       input{r#type:"date","aria-label":label.time,value:"{view.day}",onchange:move|e|{st.write().day=e.value();bridge("filter-date",&e.value());}}
       button{class:"link",onclick:move |_|{let mut s=st.write();s.day.clear();s.by_model.clear();bridge("filter-date","");},"{label.reset}"}
     }
     p{class:"subtext","{label.requests} · {calls.len()} · " bdi{{dollars(calls.iter().map(|a|a.amount()).sum())}}}
     {history(st,region,&calls)}
    }
}
pub fn play(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    let entries = [
        (
            label.keywords,
            label.description,
            "BurnCloud · API · AI · Token",
        ),
        (label.translate, label.slogan, "One API for many models."),
        (
            label.code,
            label.mean,
            "def mean(values):\n    return sum(values) / len(values) if values else None",
        ),
    ];
    let (_, prompt, reply) = entries[view.exercise];
    rsx! {
     div{class:"table-head",h2{"{label.play}"}{selector(st,region,view.account.model)}}
     p{class:"subtext","{label.play_info}"}
     div{class:"tabs",for (i,(n,_,_)) in entries.into_iter().enumerate(){
       button{"aria-pressed":(view.exercise==i).to_string(),onclick:move |_|{let mut s=st.write();s.exercise=i;s.played=false;},"{n}"}
     }}
     div{class:"prompt",small{"{label.input}"}p{"{prompt}"}}
     div{class:"actions",button{class:"primary",onclick:move |_|st.write().simulate(33,14),i{class:"play"}"{label.run}"}a{class:"link",href:region.href("docs/chat"),"{label.view}"}}
     if view.played{div{class:"prompt",role:"status",small{"{view.model().name} · {label.output}"}pre{dir:"ltr","{reply}"}small{"33 + 14 Token · "{dollars(view.receipt.amount())}}}}
    }
}
fn keys(st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    rsx! {
     div{class:"table-head",h2{"{label.keys}"}{input_button(st,"primary",label.new_key,Popup::NewKey)}}
     p{class:"subtext","{label.key_info}"}
     div{class:"keys",
       for (i,item) in view.account.keys.iter().enumerate(){
         div{class:"key-row",
           div{h3{"{item.name}"}code{dir:"ltr","bc-demo-••••"}}
           if item.value.is_empty(){span{"{label.revoked}"}}else{
              div{class:"actions",{copy_button(st,label.copy,label.copied,item.value.clone())}{input_button(st,"link",label.revoke,Popup::Revoke(i))}}
           }
         }
       }
     }
     a{href:region.href("docs/auth"),class:"link","{label.auth}"}
    }
}
pub fn new_key(mut st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    rsx! {
    form{id:"newkey",onsubmit:move|e|{
       e.prevent_default();
       let mut s=st.write();let name=s.key_name.trim().to_owned();
       if name.is_empty(){return}
       s.account.keys.push(DemoKey{name,value:format!("bc-demo-{}",bridge("id",""))});
       s.open(Popup::None);s.save();
    },label{"{label.new_key}" input{required:true,maxlength:28,id:"keyname",value:"{view.key_name}",oninput:move |e|st.write().key_name=e.value()}}
    p{class:"subtext","{label.key_info}"}button{class:"primary",r#type:"submit","{label.new_key}"}}
    }
}
fn settings(st: Signal<State>, region: Region, view: &State) -> Element {
    let label = region.w;
    rsx! {
     h2{"{label.settings}"}h3{"{label.priority}"}p{class:"subtext","{label.routing_help}"}{plan_buttons(st,region,view.plan())}
     a{class:"link",href:region.href("models"),"{label.saved} · "{view.account.stars.iter().filter(|b|**b).count().to_string()}}
     h3{"{label.demo}"}
     div{class:"actions",if view.db.active.is_empty(){a{class:"primary",href:region.href("login"),"{label.login}"}a{class:"link",href:region.href("register"),"{label.register}"}}{input_button(st,"link",label.clear,Popup::Clear)}}
    }
}
