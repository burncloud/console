//! Dioxus page styles. Only the active section's rules are rendered with the shell.
use dioxus::prelude::*;

pub(super) fn styles(section: &str) -> Element {
    rsx! {
        style { dangerous_inner_html: SHELL }
        if section == "home" {
            style { "data-section":"home", dangerous_inner_html: HOME }
        }
        if matches!(section, "models" | "pricing" | "console") {
            style { "data-section":"market", dangerous_inner_html: MARKET }
        }
        if section == "models" {
            style { "data-section":"models", dangerous_inner_html: MODEL_INDEX }
        }
        if !matches!(section, "home" | "models" | "pricing") {
            style { "data-section":"workspace", dangerous_inner_html: WORKSPACE }
        }
        if section == "pricing" {
            style { "data-section":"pricing", dangerous_inner_html: PRICING }
        }
    }
}

const HOME: &str = r"
body[data-page=home]:has(.api-home) {
  --action:#82b4ff;
  --action-text:#0b1220;
  --edge:#647b9b;
  --soft:#b7c4d8;
  --pad:max(5.5vw, (100% - 1200px) / 2);
}
:root[data-color=day] body[data-page=home]:has(.api-home) {
  --action:#175cd3;
  --action-text:white;
  --edge:#71839e;
  --soft:#475467;
}
:root[data-edition=modern] body[data-page=home]:has(.api-home) .glass {
  background:var(--glass);
}
:root[data-edition=modern] body:has(.api-home) #top .console-link:not(:hover) {
  background:transparent;
  color:var(--text);
  border-color:var(--edge);
}
.api-home {
  margin-inline:var(--pad);
  color:var(--text);
  font-size:1rem;
  line-height:1.55;
  overflow-wrap:anywhere;
}
.api-intro {
  display:grid;
  grid-template-columns:minmax(0,7fr) minmax(0,5fr);
  align-items:center;
  padding-block:clamp(28px,6vh,72px);
  gap:clamp(12px,2vw,32px);
}
.api-copy h1 {
  font-size:clamp(2.6rem,4vw,3.375rem);
  line-height:1.15;
  letter-spacing:-.035em;
  text-wrap:balance;
}
.api-copy h1 span {display:inline-block}
:lang(zh-CN) .api-copy h1 {
  font-size:clamp(2.35rem,3.6vw,3rem);
  line-height:1.25;
  letter-spacing:0;
}
.api-copy p {color:var(--soft);font-size:1.125rem;line-height:1.65;margin-block:20px 30px}
.api-copy p span {display:block;text-wrap:pretty}
.api-start,.api-tests {display:flex;flex-wrap:wrap;align-items:center;gap:12px}
.api-home :is(a,button) {
  display:inline-flex;
  align-items:center;
  justify-content:center;
  gap:8px;
  min-height:44px;
  line-height:1.4;
  text-align:center;
}
.api-start a,.api-home .outline {
  border:1px solid var(--edge);
  color:var(--text);
  background:transparent;
  border-radius:8px;
  padding:11px 20px;
  min-height:48px;
}
.api-home .link {color:var(--action)}
.api-start a:hover,.api-home .outline:hover {background:var(--hover);border-color:var(--action)}
.api-start .api-primary {
  color:var(--action-text);
  border-color:var(--action);
  background:var(--action);
  font-weight:700;
}
.api-start .api-primary:hover {background:var(--action);filter:brightness(1.08)}
.api-copy .node-entry {margin-top:12px;font-size:.95rem;text-align:start}
.api-globe {position:relative;isolation:isolate;aspect-ratio:1.12;pointer-events:none;filter:saturate(.72) brightness(.81)}
.api-globe #world {inset:0;width:100%;height:100%;mask-image:none}
.api-globe .world-art {justify-content:center;padding:0}
.api-globe .world-svg {width:92%;height:100%}
.api-globe .hero-wave {display:none}
.api-globe .world-orbit {animation:none}
.api-offer {
  display:flex;
  align-items:center;
  justify-content:space-between;
  flex-wrap:wrap;
  gap:18px 28px;
  padding-block:24px;
  border-top:1px solid var(--line);
  font-size:.9375rem;
}
.api-picker {display:grid;gap:5px;justify-items:start;flex:1 1 220px;max-width:330px;min-width:0}
.api-picker .selectmodel {width:100%;min-height:46px;border:1px solid var(--edge);border-radius:8px;padding-inline:12px}
.api-offer p,.api-rates small,.api-rates .subtext {color:var(--soft)}
.api-rates {flex:1 1 335px;min-width:0}
.api-rates small {font-size:.875rem}
.api-rates .subtext {font-size:.875rem;margin-block:4px}
.api-rates .tariff {display:flex;flex-wrap:wrap;gap:12px 28px;margin-top:8px}
.api-rates .tariff span {display:grid;gap:4px;color:var(--soft);font-size:.875rem}
.api-rates .tariff b {color:var(--text);font-size:1rem;font-variant-numeric:tabular-nums;overflow-wrap:normal}
.api-tests {gap:20px;align-self:end}
.api-home .providers {margin:0;min-height:0;gap:12px;flex-wrap:wrap}
.api-home .providers:empty {display:none}
.api-home .providers a {font-size:.975rem;font-weight:400}
@media(max-width:1020px) {
  .api-intro {grid-template-columns:minmax(0,3fr) minmax(0,2fr)}
  .api-copy h1,:lang(zh-CN) .api-copy h1 {font-size:2.25rem}
  .api-copy p {font-size:1rem}
  .api-start a {padding-inline:14px}
  .api-tests {align-self:center}
}
@media(max-width:740px) {
  body[data-page=home]:has(.api-home) {--pad:clamp(16px,5.15vw,24px)}
  .api-intro {display:flex;flex-direction:column;align-items:stretch;gap:6px;padding-block:32px 12px}
  .api-copy h1 {font-size:clamp(1.875rem,8.8vw,2.125rem);line-height:1.19}
  :lang(zh-CN) .api-copy h1 {font-size:clamp(1.875rem,8.25vw,2rem);line-height:1.3}
  .api-copy p {margin-block:14px 20px;line-height:1.6}
  .api-start {display:grid;grid-template-columns:1fr;gap:8px}
  .api-start a {padding-inline:10px}
  .api-copy .node-entry {margin-top:8px;font-size:.875rem}
  .api-globe {align-self:center;width:min(100%,280px,34vh)}
  .api-offer {display:grid;grid-template-columns:minmax(0,1fr);gap:14px;padding-block:16px}
  .api-offer>.link {justify-self:start}
  .api-picker {max-width:none}
  .api-rates .tariff {display:grid;gap:8px}
  .api-rates .tariff span {display:flex;justify-content:space-between;flex-wrap:wrap;gap:4px 12px}
  .api-rates .tariff b {margin-inline-start:auto;text-align:end}
  .api-tests {justify-content:space-between;gap:8px}
  .api-home .providers {display:flex;gap:6px 20px;justify-content:center}
  .api-home .providers a {min-height:44px}
}
";

const SHELL: &str = r"
.local-plan{overflow-wrap:anywhere;min-width:0;max-width:100%;margin-block:1.25rem;line-height:1.65}
.local-plan code{white-space:normal;word-break:break-all}
.local-plan summary,.local-plan a{cursor:pointer;min-height:44px;padding:.5em 0}
.local-plan .node-release{border:1px solid var(--line);margin:1em 0;padding:1em}
.local-plan article p{margin-block:.7em}

.node-access,.node-actions,.node-link{display:flex;align-items:center;flex-wrap:wrap;gap:.7em 1.25em;min-width:0}
.node-access{justify-content:center;padding:1rem;text-align:center;color:var(--soft)}
.try .node-entry,.node-access a,.node-actions a,.node-link button{display:inline-flex;align-items:center;min-height:44px}
.try .node-entry{font-size:.9em;justify-self:start;margin-block-start:.4rem}
.node-page{max-width:68rem;margin-inline:auto;overflow-wrap:anywhere;font-size:1rem;line-height:1.6;font-variant-numeric:tabular-nums}
.node-page h2{margin:0;font-size:1.2rem;line-height:1.4}
.node-page p{max-width:68ch;margin:.6rem 0;color:var(--body)}
.node-page .node-intro{max-width:78ch;margin:0 0 1.5rem}
.node-main{display:grid;grid-template-columns:minmax(0,1.6fr) minmax(0,1fr);gap:clamp(24px,4vw,56px);align-items:start}
.node-main .node-release,.node-guide{min-width:0;padding:clamp(16px,2.3vw,28px)}
.node-main .node-release{border:1px solid var(--line);border-radius:12px;background:var(--control)}
.node-page #node-unavailable{color:var(--text)}
.node-page .node-cost,.node-release small{font-size:.9rem;color:var(--body)}
.node-page code{white-space:normal;overflow-wrap:anywhere;min-width:0;max-width:100%;user-select:all}
.node-link{border-block-start:1px solid var(--line);padding-top:16px;margin-top:16px;gap:8px 16px;justify-content:space-between}
.node-link code{display:block;font-size:.875rem;line-height:1.55}
.node-link code span{display:inline-block;max-width:100%;vertical-align:top}
.node-page .node-link button,.node-guide a,.node-page>a,.node-page .local-plan a{
  display:inline-flex;align-items:center;justify-content:center;min-height:44px;max-width:100%;white-space:normal
}
.node-page .node-link button{border:1px solid var(--accent-line,var(--line));border-radius:8px;padding-inline:14px;background:var(--accent-fill,var(--panel))}
.node-page .node-link button:hover{border-color:currentColor}
.node-page .node-link button:not([data-dioxus-id]){display:none}
.node-release small{display:block;margin-top:8px}
.node-guide{padding-inline:0}
.node-guide a{margin-top:8px}
.node-page .local-plan{margin:28px 0 0;padding-top:24px;border-block-start:1px solid var(--line)}
.node-page .local-plan p[dir=ltr]{font-family:var(--mono);font-size:.9rem}
.node-page .local-plan summary{color:var(--hi);width:fit-content;max-width:100%}
.node-page .node-actions{margin-top:12px}
.node-page .node-actions a{white-space:normal;max-width:100%}
.node-page .node-steps{max-width:70ch;padding-inline-start:1.6rem;margin:20px 0}
.node-steps li{padding-inline-start:8px}
.node-steps li+li{margin-top:20px}
.node-steps li::marker{color:var(--hi);font-weight:600}
@media(max-width:820px){
  .node-main{grid-template-columns:minmax(0,1fr)}
  .node-guide{padding:0}
}
@media(max-width:700px),(pointer:coarse){
  .node-page .node-intro{margin-bottom:16px}
  .node-link{flex-direction:column;align-items:stretch;gap:12px}
  :root[data-edition=modern] .node-page .node-link button.link{background:var(--hi);color:var(--ink);font-weight:700}
  .node-page .node-link button,.node-guide a{width:100%}
}
@media(max-width:1240px){#top .nav .node-nav{display:none}}
@media(max-width:700px),(pointer:coarse){.node-page .node-setup{display:none!important}.try .node-entry{justify-self:center}}

#body footer.site-links{display:block;height:auto;padding:1rem 1rem max(1rem,env(safe-area-inset-bottom));direction:inherit}
.site-links nav{display:flex;flex-wrap:wrap;gap:.5rem 1.5rem;justify-content:center;font-size:.9rem}
.site-links a{padding-block:.5rem}
.skip-content{position:absolute;inset-inline-start:12px;top:6px;z-index:20;transform:translateY(-150%);background:var(--glass);color:var(--hi);border:1px solid currentColor;border-radius:6px;padding:10px}
.skip-content:focus{transform:none}
#body:focus{outline:none}
:root #top .utilities :is(#locale,#tint,.menu),#modal .pophead button{min-height:44px;min-width:44px}
:root #top :is(.nav a,.brand),#modal .main-links a{min-height:44px}
:root #top .nav a[aria-current=page]{text-underline-offset:.45em}
:root #modal .pophead{gap:12px}
:root #modal .regions a{padding-inline:12px;border-radius:8px}
:root #modal .regions a[aria-current=page]{background:var(--accent-fill,var(--panel));color:var(--hi)}
:root #body footer.site-links{margin-top:12px;border-top:1px solid var(--line);padding-block:12px max(12px,env(safe-area-inset-bottom))}
:root .site-links nav{gap:2px 24px}
:root .site-links .link{font-size:.9375rem;min-height:44px;color:var(--soft);text-decoration:underline;text-underline-offset:4px;text-decoration-color:var(--dim)}
:root .site-links .link:hover{color:var(--hi);text-decoration-color:currentColor}
:root .policy-reader{max-width:calc(48rem + 2 * var(--pad));line-height:1.75;overflow-wrap:anywhere}
:root .policy-reader .heading{margin-bottom:24px;flex-wrap:wrap;gap:10px}
:root .policy-reader .heading:after{display:none}
:root .policy-reader .doc{font-size:1rem;max-width:68ch}
:root .policy-reader address{font-style:normal;padding:20px;background:var(--panel);border:1px solid var(--line);border-radius:12px;margin-bottom:20px}
:root .policy-reader address .link{display:inline-flex;max-width:100%;overflow-wrap:anywhere;text-align:start}
#nav-retry{position:fixed;inset-inline:12px;bottom:max(16px,env(safe-area-inset-bottom));background:var(--panel);color:var(--text);border-radius:12px;display:flex;flex-wrap:wrap;align-items:center;justify-content:center;gap:6px 16px;max-width:40rem;margin:auto;padding:8px 16px;z-index:100;border:1px solid var(--line)}
#nav-retry button{min-width:44px;min-height:44px;color:var(--hi);font-weight:700}
#status{overflow-wrap:anywhere;bottom:max(20px,env(safe-area-inset-bottom));line-height:1.5}
#status[data-copy=true]:not(:empty){animation:copy-notice 2.4s forwards}
@keyframes copy-notice{0%,85%{opacity:1}100%{opacity:0;visibility:hidden}}
@media(prefers-reduced-motion:reduce){#status[data-copy=true]:not(:empty){animation-timing-function:step-end}}
@media(max-width:440px){
  :root #top .utilities{gap:2px}
  :root #top .utilities :is(#locale,#tint,.menu){padding-inline:2px}
  :root #top .brand{min-width:0}
  :root .site-links nav{gap:2px 16px}
  :root .policy-reader address{padding:14px}
}

.world-art{position:absolute;inset:0;z-index:0;pointer-events:none;display:flex;align-items:center;justify-content:center}
.hero .mast,.hero .try{position:relative;z-index:1}
.world-svg{width:min(78vw,420px);height:min(78vw,420px);overflow:visible}
.hero-wave{position:absolute;left:0;right:0;bottom:0;width:100%;height:34%;pointer-events:none}
@media(min-width:1021px){.worldslot{position:static}.world-art{justify-content:flex-end;padding-inline-end:clamp(12px,5vw,80px)}.world-svg{width:min(42vw,560px);height:min(42vw,560px)}}
.world-sea{fill:url(#world-fill)}.world-air{fill:url(#world-glow);opacity:.85}
.world-rim{fill:none;stroke:url(#world-rim);stroke-width:1.7}
.world-land{fill:#e9fbff;opacity:.92}.world-grid{fill:none;stroke:#6ebcff;stroke-width:.55;opacity:.28}
.world-coast{fill:none;stroke:#b7e4ff;stroke-width:.8;opacity:.7}
.hero .field{background:radial-gradient(ellipse 46% 52% at 74% 42%,#3d78ff44,transparent 72%),radial-gradient(ellipse 90% 28% at 70% 92%,#4d7dff33,transparent 74%)}
.world-arc{fill:none;stroke:#9fd4ff;stroke-width:1.05;stroke-linecap:round;opacity:.92}
.world-orbit{fill:none;stroke:#8ec4ff;stroke-width:.9;opacity:.55}
.world-orbit.alt{stroke:#c9b6ff;opacity:.4}
.world-hub{fill:#f4ffff}.world-origin{fill:#f4ffff}
.world-halo-city{fill:#59cbff;opacity:.28}
.world-wave{fill:none;stroke:#6aa8ff;stroke-width:.85}
:root[data-color=day] .world-sea{fill:#7eabea}:root[data-color=day] .world-land{fill:#0a2a6c}
:root[data-color=day] .world-coast{stroke:#12356f;opacity:.55}:root[data-color=day] .world-grid{stroke:#2f5fb8;opacity:.28}
:root[data-color=day] .world-air{opacity:.55}:root[data-color=day] .world-arc{stroke:#1f62d0}
:root[data-color=day] .world-hub,:root[data-color=day] .world-origin{fill:#12356f}
:root[data-color=day] .world-wave{stroke:#3d6fd0}:root[data-color=day] .hero-wave{opacity:.9}
:root[data-color=day] .hero .field{background:radial-gradient(ellipse 46% 52% at 74% 42%,#7aa7ff33,transparent 72%),radial-gradient(ellipse 90% 28% at 70% 92%,#6d8dff22,transparent 74%)}
#world{opacity:1}:root:not([data-globe]) #world{opacity:0}:root[data-globe] .world-art{display:none}
.hero .hero-row,.hero .try{min-height:48px}
.hero-row [role=status],.hero-row select.selectmodel{display:flex;align-items:center;justify-content:center;min-height:48px;flex:1;min-width:0;text-align:center;color:var(--text)}
@media(max-width:700px){
  :root[data-edition=modern] .hero .hero-row>span{display:inline-flex!important;align-items:center;flex:none;min-width:2.6em;padding-inline:6px 2px;white-space:nowrap}
  :root[data-edition=modern] .hero .hero-row{display:grid!important;grid-template-columns:max-content 44px minmax(0,1fr) 44px;align-items:center;gap:0;padding:2px 4px}
  :root[data-edition=modern] .hero .hero-row .step{width:44px;min-width:44px}
  :root[data-edition=modern] .hero .hero-row [role=status],:root[data-edition=modern] .hero .hero-row select.selectmodel{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding-inline:6px;justify-content:center}
}
@media(max-width:1020px){.worldslot{position:relative}.world-art{justify-content:center;padding:0}}
@media(prefers-reduced-motion:no-preference){.world-orbit{animation:world-spin 48s linear infinite;transform-origin:200px 200px}.world-orbit.alt{animation-duration:64s;animation-direction:reverse}}
@keyframes world-spin{to{transform:rotate(360deg)}}
#modal.region-dialog{width:min(486px,calc(100% - 24px))}
#modal .regions{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:4px}
#modal .regions a{min-height:44px;min-width:0;padding:.65em .85em;border:0}
#modal .regions strong{flex:auto;min-width:0;overflow-wrap:anywhere;text-align:start}
#modal .regions .auto{grid-column:1/-1;border-bottom:1px solid var(--dim);margin-block-end:4px}
#modal .regions a[aria-current=page] strong:before{margin:0;margin-inline-end:.5em;vertical-align:.12em;box-shadow:none}
#modal .regions a:focus-visible{outline:2px solid var(--hi);outline-offset:-2px}
@media(max-width:379px){#modal .regions{grid-template-columns:1fr}}
.page .doc .base-label{color:var(--soft);font-size:.9em;margin:.95em 0 .42em}
.page .doc .baseurl{margin-top:0}
.dash .output-cap{display:flex;gap:.7em;align-items:center;flex-wrap:wrap;min-width:0}
.dash #play-limit{width:6.25em;max-width:100%;font-variant-numeric:tabular-nums}
.dash .tariff-unit{display:block;color:var(--soft);text-align:end;margin-block:.45rem .8rem}
.dash .preferences{margin-block-start:.9rem}
.doc p,.dash .subtext{overflow-wrap:anywhere}
.model-arrow{display:block;width:.46em;height:.46em;border:solid currentColor;border-width:0 1.8px 1.8px 0;transform:rotate(135deg)}
.model-arrow.next-model,[dir=rtl] .model-arrow{transform:rotate(-45deg)}
[dir=rtl] .model-arrow.next-model{transform:rotate(135deg)}
/* Touch targets and safe areas across the public site and console. */
:root[data-edition=phosphor] footer{
  padding-bottom:env(safe-area-inset-bottom,0px);
  height:calc(clamp(54px,7dvh,76px) + env(safe-area-inset-bottom,0px))
}
:root[data-edition=modern]{
  #shade{margin-inline:0}
  #top .reg:before{display:none}
  #top #tint{height:44px;width:44px;border-radius:50%;min-width:44px}
  #top #tint:hover{background:var(--hover)}
  .try select.selectmodel{font-size:inherit}
  .try .selectmodel,.try .pick{max-width:100%}
  .try select.selectmodel:hover{border-color:var(--accent-line)}
}
:root[data-edition] .machine select.selectmodel,:root[data-edition] .machine .section-picker{
  cursor:pointer;max-width:100%;padding-right:2.4em;appearance:none;
  background-image:linear-gradient(45deg,transparent 50%,currentColor 51%),linear-gradient(135deg,currentColor 50%,transparent 51%);
  background-position:right 1.12em center,right calc(1.12em - 5px) center;background-repeat:no-repeat;background-size:5px 5px
}
select option{color:var(--text);background-color:var(--glass)}
:root .hero .selectmodel:focus-visible,.page select:focus-visible{outline-offset:2px}
@media(min-width:1021px){
  :root[data-edition=modern] .hero-row>span{min-width:3em}
  :root[data-edition=modern] .hero-row{display:grid;grid-template-columns:max-content minmax(0,1fr)}
}
@media(min-width:701px) and (max-width:1020px) and (min-aspect-ratio:4/5){
  :root[data-edition=modern] .hero{min-height:452px}
  :root[data-edition=modern] .identity{border-color:var(--dim)}
  :root[data-edition=modern] .field{min-height:0}
}
@media(max-width:700px){
  :root[data-edition=modern]{
    #top .menu{min-height:44px;min-width:44px;padding:0}
    #top #locale{justify-content:center;min-width:44px}
  }
}
@media(max-height:520px){
  :root #top{min-height:48px}
  :root[data-edition=modern] #top .nav a[aria-current=page]:after{bottom:-2px}
}

/* Tall tablets can use the full width of the globe above the routing controls. */
@media(min-width:701px) and (max-width:1020px) and (max-aspect-ratio:4/5){
  :root[data-edition=modern]{
    body[data-page=home] .glass{background:radial-gradient(ellipse at 50% 49%,var(--halo),transparent 61%),var(--glass)}
    .hero{min-height:640px}
    .field{padding-block:2.7dvh}
    .mast{display:flex;flex-direction:column;justify-content:center;gap:1.5dvh}
    .identity{border:0;padding:0;flex:1}
    .identity h1{max-width:min(56vw,42dvh)}
    .slogan{font-size:clamp(1.18rem,2.5vw,1.55rem);margin-top:8px}
    .worldslot{flex:1;height:auto;max-height:54dvh;max-width:77dvh;min-height:260px}
    #world{left:0;width:100%}
    .try{width:min(100%,570px);padding:0;display:grid;gap:13px}
    .try .selectmodel{height:54px}
    .pick{display:flex;gap:10px}
    .try .pick button{flex:1;justify-content:center;min-height:52px;white-space:normal;overflow-wrap:anywhere}
    .try :is(.tablet-head,.touch-details){display:none}
    .try .actions{margin:0;gap:12px}
    .try .actions :is(.primary,.view-code){min-width:0;flex:1;min-height:54px}
  }
}

/* Modern navigation and provider links. */
:root[data-edition=modern]{
  --cta:linear-gradient(115deg,#2463e7,#4554dd);
  --cta-hi:linear-gradient(115deg,#2059d7,#3648d6);
  --pad:clamp(22px,5.6vw,118px);
  body{font-kerning:normal}
  .machine{padding-left:env(safe-area-inset-left);padding-right:env(safe-area-inset-right);padding-top:env(safe-area-inset-top)}
  main{padding-bottom:env(safe-area-inset-bottom)}
  #top{min-height:clamp(68px,8.6dvh,84px);gap:clamp(24px,4.2vw,84px)}
  #top .nav{gap:clamp(18px,2.25vw,46px)}
  #top .nav a{position:relative;min-height:44px;line-height:1.4}
  #top .nav a[aria-current=page]:after{bottom:-.19em;left:0;right:0;height:2px;background-color:var(--accent)}
  #top .nav a:hover{color:var(--hi)}
  #top .utilities{gap:clamp(10px,1.5vw,28px)}
  #top .console-link{font-weight:600;color:#fff;border:1px solid #558bfa70;background:var(--cta);padding:.55em 1.05em;line-height:1.2;min-height:40px}
  #top .console-link:is(:hover,[aria-current=page]){background:var(--cta-hi);color:white}
  #top .login,#top .reg{color:var(--body)}
  #top #locale{color:var(--soft);gap:.5em;padding-inline:.25em}
  #top #locale:hover,#top .login:hover,#top .reg:hover{color:var(--hi)}
  #top #shade{margin-inline-start:-.55em}
  .providers{
    display:flex;align-items:center;justify-content:space-between;flex:none;
    margin:0 var(--pad);min-height:clamp(80px,11dvh,112px);
    padding-block:.65em;gap:.65em;border-top:1px solid var(--line)
  }
  .providers:empty{visibility:hidden}
  .providers:not(:has(a:nth-child(4))){justify-content:center;column-gap:clamp(1rem,5vw,5rem)}
  .try .hero-row>span[role=status]{display:flex;align-items:center;min-height:48px}
  .providers a{display:inline-flex;align-items:center;min-height:44px;min-width:0;gap:.55em;color:var(--soft);font-weight:600;font-size:clamp(1rem,1.25vw,1.4rem);letter-spacing:-.02em}
  .providers .sigil{width:1.5em;height:1.5em;flex:none}
  .providers a:hover{color:var(--text)}
  .try .hero-row:first-child .selectmodel{padding-inline-end:2.55em}
  .try .hero-row>.selectmodel,.try .hero-row>.pick{min-width:0}
  .try .actions .primary{font-weight:600}
  .model-card .card-title h2{line-height:1.3}
  .page .summary{margin-block:.85em .9em}
  .page .toolbar{row-gap:.8em}
  .page .tabs button,.page .tabs a{line-height:1.25;white-space:normal}
  .page .toolbar .tabs{gap:.35rem}
  .page .toolbar .tabs button{padding-inline:.9em}
  .page .toolbar .search{padding-inline:.95em}
  .page .heading{margin-bottom:clamp(20px,2.8dvh,36px)}
  .page .heading span,.page .heading:after{display:none}
  .menu-list.main-links a[aria-current=page]{background:var(--accent-fill);color:var(--hi);font-weight:600}
  .menu-list.main-links a{justify-content:flex-start;gap:.85rem;min-height:50px}
  .menu-list.main-links .bc-icon{color:var(--soft)}
  .menu-list.main-links a[aria-current=page] .bc-icon{color:var(--hi)}
  .page .heading h1{line-height:1.2}
  .page .heading h1:lang(zh){letter-spacing:-.015em}
  .page .dash .preferences{margin-bottom:1.25em}
  .dash .usage-head{margin-bottom:.8em}
  .dash .facts{font-size:.97em}
  .dash .table-head h2,.doc h2{font-weight:600}
  .page .banner .customer-name{display:inline-flex;align-items:center;gap:.62em;color:var(--text)}
  .page .banner .customer-name .bc-icon{color:var(--hi);width:1.3em;height:1.3em}
  .page .dash summary bdi,.page .facts,.page .banner{font-variant-numeric:tabular-nums}
}
:root[data-auth=pending] :is(#top .login,#top .reg,.signed-out .actions,.signed-out .refresh-view){display:none}
:root[data-edition=modern]{
  .page .dash .tabs:not(.ranges) button{min-height:44px}
  .page .dash .ranges button{min-height:40px}
  .auth .auth-panel #auth,.auth .auth-panel .tabs{font-size:1rem}
  .auth .auth-panel .tabs{gap:.42rem}
  .auth .auth-panel .tabs a{display:inline-flex;align-items:center;justify-content:center;min-width:4.75em}
  .auth .auth-panel .primary{min-height:50px;border-radius:12px}
  .auth .auth-panel h1{line-height:1.32;text-wrap:balance;margin-bottom:.7em}
  .auth .auth-panel #auth label{font-size:.95rem;line-height:1.45;color:var(--body)}
  .auth .auth-panel #auth input{border-radius:11px;font:400 1rem/1.5 var(--sans);color:var(--text)}
  .auth .auth-panel #auth input::placeholder{color:var(--soft);font-family:var(--sans)}
  .auth .auth-panel #auth .field-help{font-size:.85rem;line-height:1.55;color:var(--soft)}
  .operations #top select{font:inherit;max-width:min(42vw,14em);text-overflow:ellipsis;padding-inline:.7rem 1.6rem;background-position:right .8em center,right calc(.8em - 5px) center}
  .operations #top .utilities{gap:.35rem}
  .page.signed-out{margin-inline:auto;display:flex;flex-direction:column;justify-content:center;align-items:center;min-height:82%;text-align:center;max-width:36rem}
  .signed-out .bc-icon{width:3rem;height:3rem;color:var(--hi);margin-bottom:1.4em}
  .signed-out .heading{margin-bottom:.75em}
  .signed-out p{line-height:1.75;margin-bottom:1.4em;text-wrap:balance;color:var(--soft)}
  .signed-out .actions{gap:.9em;justify-content:center;flex-wrap:wrap}
  .signed-out .actions :is(.primary,.outline){min-width:8em;min-height:48px}
  .signed-out .refresh-view{margin-top:1rem}
  .auth-panel .subtext{color:var(--soft)}
  .page input:not(#command):focus,.auth input:focus,.page textarea:focus{border-color:var(--accent-line);box-shadow:0 0 0 4px var(--accent-fill)}
  .page input:not(#command),.auth input,.page textarea,.section-picker{font-family:var(--sans)}
  .page .quote input.qty{font-variant-numeric:tabular-nums}
  .auth input[type=password],.page input[type=password]{font-family:var(--mono)}
  .page .doc .snippet{box-shadow:0 6px 20px -14px var(--depth)}
  .doc .snippet .codebar{padding:.45em .9em}
  .doc .snippet pre{font-size:clamp(.89rem,1vw,1rem)}
}
@media(min-width:1021px){
  :root[data-edition=modern] .hero{min-height:clamp(490px,65dvh,630px)}
  :root[data-edition=modern] .hero-row>span{font-weight:500}
  :root[data-edition=modern] .try{display:grid;grid-template-columns:minmax(0,1fr);width:min(100%,25em)}
  :root[data-edition=modern] .try .hero-row{margin:0;gap:1em;grid-template-columns:4.25em minmax(0,1fr);align-items:center}
  :root[data-edition=modern] .try .hero-row :is(.pick,select.selectmodel){width:100%}
  :root[data-edition=modern] .try .actions{display:grid;grid-template-columns:1.13fr 1fr;gap:.78em}
  :root[data-edition=modern] .try .actions :is(.primary,.view-code){min-width:0;width:100%;white-space:normal;line-height:1.35;padding-inline:.75em}
}
@media(max-width:1179px){
  :root[data-edition=modern]{
    --pad:4.1vw;
    #top{gap:2.6vw}
    #top .nav{gap:1.8vw}
    #top .utilities{gap:1.3vw}
    .providers a{font-size:1rem}
  }
}
@media(max-width:1020px){
  :root[data-edition=modern] #top{min-height:68px}
  :root[data-edition=modern] .providers{min-height:78px;gap:.3em}
  :root[data-edition=modern] .providers a{font-size:.93rem;gap:.4em}
  :root[data-edition=modern] .providers .sigil{width:1.34em;height:1.34em}
  :root[data-edition=modern] #top .console-link{font-size:.92rem;padding-inline:.76em}
  :root[data-edition=modern] #top .nav{gap:1.4vw}
}
@media(max-width:700px){
  :root[data-edition=modern]{
    --pad:clamp(16px,5vw,28px);
    #top{min-height:61px;gap:.3rem}
    #top .utilities{gap:.12rem}
    #top #shade{margin-inline-start:0}
    #top #locale{padding-inline:.25em;font-size:.875rem}
    #top .menu{margin-inline-end:0}
    .hero{min-height:540px}
    .providers{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:.1rem .5rem;min-height:0;padding-block:.5rem}
    .providers:empty{min-height:96px}
    .providers:not(:has(a:nth-child(4))){display:flex;flex-wrap:wrap;column-gap:.75rem}
    .providers a{font-size:clamp(.8rem,3.2vw,.94rem);min-height:39px;justify-content:center;gap:.3em}
    .providers .sigil{width:1.35em;height:1.35em}
    .page .toolbar .tabs button{padding-inline:.35em}
    .page .tabs{gap:.44rem}
    .page .toolbar .tabs{gap:.4rem}
    .page .doc .codebar{padding:.3em .55em}
    .page .heading h1{font-size:clamp(1.56rem,6vw,1.95rem)}
    .page>.heading{margin-bottom:1.3rem}
  }
}
@media(max-width:420px){
  :root[data-edition=modern] .providers{gap:.1rem .4rem}
  :root[data-edition=modern] .providers a{font-size:clamp(.69rem,3.25vw,.875rem)}
}
@media(max-height:580px){
  :root[data-edition=modern] #top{min-height:52px}
  :root[data-edition=modern] .providers{min-height:58px;padding-block:5px}
}
";

const MODEL_INDEX: &str = r"
body[data-page=models] {
  .toolbar{flex-wrap:wrap;gap:12px}
  .toolbar .tabs{min-width:0}
  .toolbar .tabs button{min-width:44px;min-height:44px;overflow-wrap:anywhere}
  .toolbar .search{flex:1 1 18rem;max-width:24rem;min-height:46px}
  .toolbar .search:focus-within{border-color:var(--hi)}
  .page .summary{flex-wrap:wrap;gap:.25rem 1rem;line-height:1.5}
  #count{font-variant-numeric:tabular-nums}
  .model-name,.model-name h2,.model-card p,.model-id code,.copy-id,.one-model h1{min-width:0;overflow-wrap:anywhere}
  .model-name small{margin-top:.15rem;line-height:1.45}
  .model-card .card-title .fav{width:44px;height:44px;margin:0;margin-inline-start:auto;flex:none}
  .card-title :is(.sigil,.bc-icon){flex:none;width:2rem;height:2rem}
  .model-id code{white-space:normal;user-select:all;line-height:1.55}
  .model-card :is(.model-id,.copy-id){
    display:flex;align-items:center;justify-content:space-between;gap:.5rem;
    background:var(--control,var(--glass));border:0;margin:.9rem 0 .15rem;
    min-height:44px;padding:0 .625rem;border-radius:8px;font-size:.875rem
  }
  .model-card .model-id code{font:400 .875rem/1.55 var(--mono)}
  :is(.model-id,.copy-id,.empty,.catalog-notice) .link,.one-model a{
    display:inline-flex;justify-content:center;align-items:center;min-width:44px;min-height:44px
  }
  :is(.model-id,.copy-id) .link{flex:none;max-width:48%;white-space:normal;overflow-wrap:anywhere}
  .model-card p{flex:none;margin:.6rem 0 1rem;font-size:.9375rem;line-height:1.65}
  .model-card .tariff{margin-top:auto}
  .page .tariff,.page .tariff:not(:has(span:nth-child(3))){grid-template-columns:minmax(0,1fr);gap:.42rem;padding-block:.85rem}
  .page .tariff span,.page .tariff span:nth-child(n){
    flex-direction:row;justify-content:space-between;align-items:baseline;text-align:start;
    gap:.25rem .75rem;line-height:1.5;flex-wrap:wrap
  }
  .page .tariff span b{
    margin-inline-start:auto;font:600 .9375rem/1.5 var(--mono);
    font-variant-numeric:tabular-nums;text-align:right;max-width:100%;overflow-wrap:anywhere
  }
  .cards .card-acts{justify-content:flex-start;gap:.35rem .85rem;margin-block-start:.65rem;font-size:.9rem}
  .cards .card-acts a{min-height:44px;min-width:44px}
  .cards .card-acts .outline{margin-inline-start:auto;padding-inline:.8rem}
  .catalog-notice,.cards .empty{
    grid-column:1/-1;padding:clamp(1rem,3vw,2rem);border:1px solid var(--line);
    line-height:1.6;overflow-wrap:anywhere
  }
  .catalog-notice>.link{margin-inline-end:1.25rem}
}
:root[data-edition=modern] body[data-page=models] {
  .cards{gap:clamp(1rem,1.5vw,1.4rem)}
  .model-card{
    background:var(--panel);padding:clamp(1rem,1.55vw,1.5rem);padding-bottom:.85rem;
    border-radius:14px;box-shadow:none
  }
  .model-card .model-name h2{font-size:1.125rem;line-height:1.35}
  .model-card .tariff{border-block:1px solid var(--line)}
  .catalog-notice,.cards .empty{background:var(--panel);border-radius:14px}
}
@media(max-width:1100px){
  :root body[data-page=models] .page .toolbar .search{flex:0 0 auto;width:100%;max-width:none}
}
@media(max-width:700px){
  body[data-page=models] .page .toolbar{flex-direction:column-reverse;align-items:stretch}
  body[data-page=models] .page .tabs{display:grid;grid-template-columns:repeat(3,minmax(0,1fr))}
}
@media(max-width:369px){
  body[data-page=models] .cards .card-acts{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.25rem}
  body[data-page=models] .cards .card-acts .outline{grid-column:1/-1;width:100%}
}
";

const MARKET: &str = r#"
/* Catalog, quote breakdown and details. */
.page :is(.card-title h2,.card-acts a,.tariff span,.estimate output,.table-head h2,.facts span,.key-actions details){min-width:0;overflow-wrap:anywhere}
.card-title .fav{flex:none;margin-inline-start:auto;margin-inline-end:0}
.card-title h2 a:hover{text-decoration:underline;text-underline-offset:4px}
.cards .card-acts{gap:.7em;flex-wrap:wrap;line-height:1.3}
.cards .card-acts :is(.link,.outline){text-align:center;justify-content:center}
.card-acts .outline{margin-inline-start:auto}
.page .tariff{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px}
.page .tariff:not(:has(span:nth-child(3))){grid-template-columns:repeat(2,minmax(0,1fr))}
.page .tariff span{display:flex;flex-direction:column;align-items:flex-start;gap:.22rem;font-size:.875rem}
.page .tariff b{font-size:1rem;margin:0;line-height:1.4}
.page .tariff span:last-child{align-items:flex-end;text-align:end}
.page .tariff span:nth-child(2):not(:last-child){align-items:center;text-align:center}
.one-model>.link{margin-bottom:clamp(14px,3vh,42px)}
.one-model .model-title h1{min-width:0}
.one-model .model-title .sigil{flex:none}
.one-model .model-title+p,.one-model .provider{margin-block:.6em .95em}
.one-model .actions{margin-top:1.6rem;gap:.65rem 1.4rem}
.model-id{display:flex;justify-content:space-between;align-items:center;gap:1rem;padding:.35em 1em;margin:1.2em 0 2em;background:var(--panel);border:1px solid var(--line);min-height:54px}
.model-id code{min-width:0;font-size:.96rem}
.model-id .link{flex:none}
.page .quote{grid-template-columns:minmax(190px,1.35fr) repeat(3,minmax(0,1fr)) minmax(0,1.18fr);gap:clamp(12px,1.45vw,24px);align-items:stretch}
.page .quote>*{justify-content:space-between}
.quote .qty,.quote select.selectmodel{min-width:0;width:100%;font-size:1rem}
.quote .estimate{border:0;padding:0;padding-inline-start:1.2em;border-inline-start:1px solid var(--line)}
.quote .estimate output{font-variant-numeric:tabular-nums}
.price-scroll{max-width:100%;margin-top:1em}
.rates{table-layout:fixed}
.rates th:first-child{width:37%}
.rates :is(th,td,button){overflow-wrap:anywhere;white-space:normal;min-width:0}
.rates button{max-width:100%;align-items:center}
.rates td:last-child{font-size:inherit}
.rates tr{cursor:pointer}
.rates tbody tr:is(:hover,:focus-within){background-color:var(--hover,var(--panel))}
.rates tbody tr.active{background-color:var(--accent-fill,var(--shadow));color:var(--hi)}
.rates .active td:first-child{box-shadow:inset 3px 0 var(--hi)}
.rates .rate-label{display:none}
:root[dir=rtl] .rates .active td:first-child{box-shadow:inset -3px 0 var(--hi)}
:root[data-edition=modern]{
  .model-card .card-title{gap:.7em;min-height:36px}
  .model-card .card-title .fav{align-self:center;margin-top:0;border-radius:9px}
  .card-title .fav:hover{background:var(--hover)}
  .model-card p{margin-block:.8em 1.1em;color:var(--soft);line-height:1.6}
  .cards{gap:clamp(14px,1.6vw,25px)}
  .cards .card-acts{margin-top:.85em}
  .card-acts .outline{background:var(--accent-fill);border-color:var(--accent-line);color:var(--hi)}
  .card-acts .outline:hover{background:var(--accent);color:var(--ink)}
  .model-id{border-radius:12px;background:var(--control)}
  .one-model .tariff{border-radius:14px;border:1px solid var(--line);background:var(--control);padding:1.2em}
  .one-model .tariff b{font-size:clamp(1.1rem,2vw,1.75rem)}
  .rates tbody tr.active button{font-weight:700}
}
@media(max-width:1150px){
  .page .quote{grid-template-columns:repeat(3,minmax(0,1fr))}
  .quote .calcSelect{grid-column:1/-1}
  .quote .estimate{grid-column:1/-1;display:flex;flex-direction:row;align-items:center;gap:.75em;flex-wrap:wrap;padding:1em 0 0;border:none;border-top:1px solid var(--line)}
  .quote .estimate output{min-height:0}
}
@media(max-width:700px){
  .page .quote{grid-template-columns:repeat(2,minmax(0,1fr))}
  .quote label:last-of-type{grid-column:1/-1}
  .page .quote input.qty{font-size:1rem}
  .rates,.rates tbody{display:block}
  .rates thead{position:absolute;clip-path:inset(50%);height:1px;width:1px;overflow:hidden}
  .rates tbody tr{display:grid;padding:.35em .8em .9em;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 .66rem;border-bottom:1px solid var(--dim)}
  .rates tbody tr.active{box-shadow:inset 3px 0 var(--hi)}
  :root[dir=rtl] .rates tbody tr.active{box-shadow:inset -3px 0 var(--hi)}
  :root .rates tbody tr.active td:first-child{box-shadow:none}
  .price-scroll .rates tbody td{display:block;min-width:0;text-align:start;font-size:.95rem;padding:0;border:0}
  .rates td:first-child{grid-column:1/-1}
  .rates td button{font-size:1rem;width:100%;min-height:44px;justify-content:space-between}
  .rates td button[aria-pressed=true]:after{content:"✓";flex:none}
  .rates .rate-label{display:block;color:var(--soft);font-size:.82rem;margin-bottom:.22em}
  .one-model>.link{margin-bottom:8px}
  .one-model .tariff{padding:.85em}
  .one-model .actions .primary{width:100%}
  .one-model .actions{justify-content:space-around;gap:.65em;margin-top:1.1em}
  .one-model .model-id{margin-bottom:1.4em}
  :root[data-edition=modern] .one-model .tariff b{font-size:1rem}
}
@media(max-width:400px){
  .page .card-acts{column-gap:.92rem;font-size:.91rem}
  .page .card-acts .outline{padding-inline:.55em}
  .page .tariff b{font-size:.935rem}
  .page .tariff{gap:.38rem}
  .price-scroll .rates tbody tr{padding-inline:.48em}
}
"#;

const PRICING: &str = r"
.pricing-page{max-width:1392px;line-height:1.5;overflow-wrap:anywhere}
.pricing-page .heading{margin-block-end:1.1rem}
.pricing-page .estimator{
  grid-template-columns:minmax(0,1.4fr) repeat(3,minmax(0,1fr));
  gap:1rem 1.25rem;padding:clamp(.95rem,2vw,1.8rem);align-items:stretch
}
.pricing-page .preview-quote{grid-template-columns:minmax(0,1.4fr) repeat(2,minmax(0,1fr))}
.pricing-page .estimator :is(label,.calcSelect){justify-content:space-between;gap:.45rem;font-size:.94rem}
.pricing-page .estimator :is(input.qty,.selectmodel){
  width:100%;min-width:0;min-height:46px;font-size:1rem;font-variant-numeric:tabular-nums
}
.pricing-page .estimator .selectmodel span{min-width:0;overflow-wrap:anywhere}
.pricing-page .estimator input.qty[aria-invalid=true]{border-color:currentColor;border-style:dashed}
.pricing-page #qty-hint{grid-column:1/-1;margin:0;color:var(--text);font-size:.94rem}
.pricing-page #qty-hint:empty{display:none}
.pricing-page .estimator .estimate{
  grid-column:1/-1;display:flex;align-items:center;flex-flow:row wrap;justify-content:space-between;
  gap:.4rem 1rem;border:0;border-top:1px solid var(--line);padding:1rem 0 0
}
.pricing-page .estimate small{font-size:.94rem;color:var(--body)}
.pricing-page .estimate output{
  display:block;min-height:0;line-height:1.25;font-size:clamp(1.25rem,2vw,2rem);
  font-variant-numeric:tabular-nums;white-space:normal;letter-spacing:-.02em
}
.pricing-page .estimator .selected-cost{
  grid-column:1/-1;display:grid;grid-template-columns:repeat(3,minmax(0,1fr));
  gap:.65rem 1rem;padding:1rem;background:var(--control,var(--glass));border:1px solid var(--line);
  border-radius:10px;color:var(--soft);font-size:.9rem
}
.pricing-page .preview-quote .selected-cost{grid-template-columns:repeat(2,minmax(0,1fr))}
.pricing-page .cost-key,.pricing-page .cost-unit{grid-column:1/-1}
.pricing-page .cost-key{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:baseline;gap:.25rem 1rem}
.pricing-page .cost-key>bdi{font-size:1rem;font-weight:600;color:var(--text)}
.pricing-page .cost-unit{padding-bottom:.55rem;border-bottom:1px solid var(--line)}
.pricing-page .cost-rate bdi{
  display:block;margin-top:.18rem;font-variant-numeric:tabular-nums;font-size:1rem;
  font-weight:600;color:var(--text);white-space:normal
}
.pricing-page>.subtext{font-size:.93rem;line-height:1.65;margin-block:.85rem}
.pricing-page>.actions{gap:.75rem 1.25rem;flex-wrap:wrap;margin-bottom:1.65rem}
.pricing-page :is(.link,.primary){display:inline-flex;align-items:center;min-height:44px;white-space:normal}
.pricing-page h2{font-size:clamp(1.1rem,1.45vw,1.4rem);line-height:1.4}
.pricing-page #catalog-status{margin-block:1rem}
.pricing-page .price-table{font-variant-numeric:tabular-nums;table-layout:fixed;font-size:1rem}
.pricing-page .price-table th:first-child{width:34%}
.pricing-page .price-table tbody tr{cursor:pointer}
.pricing-page .price-table tbody td{padding-block:.65rem;font-size:1rem}
.pricing-page .price-table td button{min-width:0;max-width:100%;min-height:44px;white-space:normal;text-align:start;overflow-wrap:anywhere}
.pricing-page .price-table td small{display:block;color:var(--soft);font-size:.85rem}
.pricing-page .price-table bdi{white-space:normal;word-break:normal}
.pricing-page .price-table .rate-label{display:none}
@media(max-width:1000px){
  .pricing-page .estimator{grid-template-columns:repeat(3,minmax(0,1fr))}
  .pricing-page .preview-quote{grid-template-columns:repeat(2,minmax(0,1fr))}
  .pricing-page .calcSelect{grid-column:1/-1}
}
@media(max-width:880px){
  .pricing-page .price-table,.pricing-page .price-table tbody{display:block}
  .pricing-page .price-table thead{position:absolute;clip-path:inset(50%);height:1px;width:1px;overflow:hidden}
  .pricing-page .price-table tbody tr{
    display:grid;grid-template-columns:minmax(0,1fr);margin-bottom:.8rem;padding:.7rem 1rem 1rem;
    border:1px solid var(--line);border-radius:12px;gap:.4rem;background:var(--panel)
  }
  .pricing-page .price-table tbody tr.active{border-color:var(--hi);background:var(--accent-fill,var(--shadow))}
  .pricing-page .price-table tbody td{display:block;text-align:start;min-width:0;padding:0;border:0}
  .pricing-page .price-table tbody td:first-child{padding-bottom:.35rem;border-bottom:1px solid var(--line);box-shadow:none}
  .pricing-page .price-table td button{width:100%;justify-content:space-between}
  .pricing-page .price-table tbody td:not(:first-child){display:flex;justify-content:space-between;gap:.2rem .8rem;flex-wrap:wrap;align-items:baseline}
  .pricing-page .price-table .rate-label{display:block;font-size:.89rem;color:var(--soft);margin:0}
  .pricing-page .preview-rates tbody td:last-child{display:none}
}
@media(max-width:660px){
  :root .pricing-page .estimator,:root .pricing-page .estimator .selected-cost{grid-template-columns:minmax(0,1fr);gap:.8rem}
  .pricing-page .estimator .selected-cost{padding:.8rem}
  .pricing-page .cost-rate{display:flex;align-items:baseline;flex-wrap:wrap;justify-content:space-between;gap:.2rem .7rem}
  .pricing-page .cost-rate bdi{margin:0}
  .pricing-page .estimate output{font-size:1.17rem}
}
@media(max-width:440px){
  .pricing-page .cost-rate bdi,.pricing-page .price-table td:not(:first-child) bdi{flex-basis:100%;text-align:start}
  .pricing-page .price-table tbody tr{gap:.6rem}
}
";

const WORKSPACE: &str = r#"
/* Documentation, sign-in and consoles share the same reading rhythm. */
.page .side>a,.operations .side button{min-width:0;overflow-wrap:anywhere}
.page .doc .baseurl{
  padding:.25em .82em;gap:.7em;background:var(--panel);border:1px solid var(--line);
  justify-content:space-between;flex-wrap:nowrap;margin:1.1em 0 1.5em
}
.baseurl code,.codebar bdi,.endpoint b,.stats b,.records bdi,.facts bdi,.facts b{min-width:0;overflow-wrap:anywhere}
.doc .baseurl button,.codebar>.link{flex:none}
.doc p,.doc li{max-width:72ch;line-height:1.8}
.doc .errors>div{display:grid;grid-template-columns:minmax(14em,32%) minmax(0,1fr);align-items:baseline;gap:1em}
.doc .errors p{margin:0}
.doc .errors code{font-size:.95em;color:var(--hi)}
.doc .actions{margin-top:1.5em}
.page .snippet pre,.page .doc>pre{line-height:1.66;tab-size:2;word-break:normal;overflow-wrap:anywhere}
.page .snippet .codebar{row-gap:.35em}
.page .snippet .codebar .link{margin-inline-start:auto}
.page .snippet .codebar button{min-height:40px}
.page .side a .bc-icon{flex-shrink:0}
.auth-panel #hint:empty,.actions:empty,.operations .page p[role=status]:empty,.dash p[role=status]:empty{display:none}
#hint.auth-error{color:#ffb4a8;background:#ff5c4a28;border:1px solid #ff8a7888;border-inline-start:4px solid #ffb4a8;border-radius:10px;padding:.72em .9em;font-weight:600;line-height:1.5}
:root[data-color=day] #hint.auth-error{color:#9f1d16;background:#fdecea;border-color:#e7a39c;border-inline-start-color:#9f1d16}
:root[data-edition=phosphor] #hint.auth-error{color:#ffb199;background:#ff6a4a22;border-color:#ff8a7088;border-inline-start-color:#ffb199;border-radius:0}
:root[data-edition=phosphor][data-color=amber] #hint.auth-error{color:#ffc4b0;background:#ff6a4a28;border-color:#ff9a7a88;border-inline-start-color:#ffc4b0}
.page .banner{gap:1rem;flex-wrap:wrap;margin-bottom:1.4em}
.banner :is(span,bdi,code){min-width:0;overflow-wrap:anywhere}
.banner [role=status]:empty{display:none}
.banner button{margin-inline-start:auto}
.dash>.refresh-view{margin-top:1em;font-size:.95em}
.dash .usage-head{margin-bottom:.6em}
.dash .ranges{margin:0 0 1em;gap:6px}
.dash .ranges button{min-width:54px}
.dash .stats{margin-bottom:.8em}
.dash .stats b{font-size:clamp(1.15rem,1.85vw,2rem);letter-spacing:-.02em;line-height:1.25}
.dash .stats small{overflow-wrap:anywhere}
.dash .records{margin-block:.75em 1.7em}
.dash .records details{margin:0;border-top:0;padding:0}
.dash .records summary{min-height:48px;align-items:center;gap:.75em;line-height:1.5}
.dash .records summary:before{content:"›";flex:none;font:1.2em/1 var(--mono);transition:transform .15s;color:var(--soft)}
.dash .records details[open] summary:before{transform:rotate(90deg)}
.dash .records summary bdi:first-child{margin-inline-end:auto}
.dash .records summary bdi:last-child:not(:first-child){text-align:end;font-variant-numeric:tabular-nums}
.dash .records details[open]{padding-bottom:.8em}
.dash .records details code{margin:0 0 .5em;color:var(--soft);font-size:.9rem}
.dash .records summary:hover,.dash .records details[open] summary{color:var(--hi)}
.dash .table-head{min-width:0;gap:.75rem 1rem}
.dash .table-head input{max-width:100%}
.dash .key-actions{border-bottom:1px solid var(--line);margin:0;gap:.85em}
.dash .key-actions details{border:0;flex:1 1 12em;margin:0}
.dash .key-actions summary{min-height:48px;overflow-wrap:anywhere}
.dash .key-actions details[open]{flex-basis:100%}
.dash .key-actions details[open] p{color:var(--soft);font-size:.91em}
.dash .key-actions button:last-child{color:var(--warning,var(--hi))}
.dash .preferences{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));margin-top:1em;gap:.8em}
.dash .preferences button{
  display:grid;justify-items:start;gap:.57em;text-align:start;white-space:normal;
  min-height:84px;padding:1.1em;border:1px solid var(--line);overflow-wrap:anywhere
}
.preferences button[aria-pressed=true],.dash .tabs button[disabled][aria-pressed=true]{opacity:1}
.preferences button small{line-height:1.4}
.dash .prompt{margin-block:1.5em;overflow-wrap:anywhere}
.dash textarea{resize:vertical;line-height:1.6;font:inherit}
.dash .table-head:has(+textarea){margin-bottom:.55em}
.dash textarea+.actions,.dash .actions+.actions{margin-top:.8em}
.dash .table-head .subtext{margin:0}
.dash .facts>div{gap:.8em}
.dash .facts span:first-child{flex:0 1 auto;overflow-wrap:anywhere}
.dash .facts>div>:last-child{min-width:0;text-align:end;overflow-wrap:anywhere}
.dash .facts b{font-variant-numeric:tabular-nums}
.operations .side{padding-inline:3px;position:static;gap:.25rem}
.operations .side button{
  display:flex;justify-content:flex-start;text-align:start;min-height:44px;
  line-height:1.4;white-space:normal;padding:.55em .75em;color:var(--soft);
  border:1px solid transparent;text-decoration:none
}
.operations .side button:hover{background:var(--hover,var(--panel));color:var(--text)}
.operations .side button[aria-current=page]{color:var(--hi);background:var(--accent-fill,var(--panel));border-color:var(--accent-line,var(--line))}
.operations .section-picker{display:none}
.operations .dash input[type=search]{margin-block:.6em .25em}
.operations .dash .actions label{min-width:0;flex:1 1 11rem}
.operations .dash .actions input{width:100%;display:block;margin-top:.35em}
.operations .dash .actions{align-items:end;margin-block:1em}
.operations .dash .actions :is(.outline,.primary){min-height:46px;overflow-wrap:anywhere;white-space:normal}
.operations .dash h4{margin:.75em 0 .3em}
.operations .dash .records .ops-record{margin-bottom:1em;padding:1em 0;min-width:0;border-bottom:1px solid var(--line)}
.operations .dash #ops-receipt{padding:.7em 1em;margin-block:1em;background:var(--panel);border-inline-start:3px solid var(--hi)}
.operations .dash #ops-receipt h3{margin-top:0}
.operations #top strong{flex:none}
.operations #top .utilities,.operations #top select{min-width:0}
.operations #top .auth{padding-inline:0}
:root[data-edition=modern]{
  --warning:#ffaba4;
  .page .baseurl{background:var(--control);border-radius:10px}
  .doc .endpoint b{color:var(--hi)}
  .page .side a,.operations .side button{border-radius:10px}
  .page .heading{gap:1em}
  .dash .model-id{border:1px solid var(--line);background:var(--control)}
  .dash .account-id{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:.2em .8em}
  .dash .account-id code{font-size:clamp(.75rem,3.19vw,.94rem);max-width:100%;overflow-wrap:anywhere;user-select:all}
  .dash .account-id button{margin-inline-start:auto}
  .dash .preferences button{background-color:var(--control);border-radius:13px}
  .dash .preferences button[aria-pressed=true]{border-color:var(--accent-line);background:var(--accent-fill)}
  .dash .preferences .bc-icon{height:1.35em;width:1.35em}
  .dash .preferences strong{font-size:1.07em}
  .dash .records details{border-bottom-color:var(--line)}
  .dash .key-actions button:last-child:hover{color:var(--text)}
  .operations .dash .records .ops-record{background-color:var(--control);border:1px solid var(--line);padding:1em 1.25em;border-radius:14px}
  .operations .dash .records article .actions{margin-bottom:0}
  .dash .records .facts>div:last-child{border-bottom:0}
  .dash .table-head small,.dash .subtext,.page .summary{line-height:1.6}
  .page .tabs :is(a,button):focus-visible{outline-offset:2px}
  .page .tabs :is(a,button){min-height:42px}
  .page .link{line-height:1.4}
}
:root[data-color=day]{--warning:#b62c30}
@media(min-width:941px){
  :root[data-edition=modern] .page .pane{grid-template-columns:clamp(208px,20%,270px) minmax(0,1fr)}
  :root[data-edition=modern] .page .side a{hyphens:auto}
}
@media(max-width:1020px){
  .operations .section-picker{display:block;width:100%;margin-bottom:1.3em}
  .operations .pane{display:block}
  .operations .pane .side{display:none}
  .dash .stats>div{padding-inline:.95em}
  .page .doc .errors>div{grid-template-columns:1fr;gap:.45em}
}
@media(max-width:700px){
  .auth{justify-content:center}
  .auth .auth-panel{margin:0 auto}
  .page .heading{margin-bottom:1em}
  .page .heading span{flex-shrink:0}
  .page .banner{margin:0 0 1.1em;gap:.3em .65em;line-height:1.45;padding:0}
  .page .doc .baseurl{gap:.6rem;padding:.25em .65em}
  .page .baseurl code{font-size:clamp(.775rem,3.52vw,.91rem);overflow-wrap:anywhere}
  .page .doc .baseurl{flex-wrap:wrap;gap:0 .45rem;min-height:50px}
  .page .doc .baseurl button{margin-inline-start:auto;min-height:42px}
  .page .doc .baseurl code{padding-block:.45em}
  .page .doc .snippet pre{white-space:pre;overflow-x:auto;overscroll-behavior-inline:contain;max-width:100%}
  .page .doc .snippet pre code{white-space:inherit;word-break:normal;overflow-wrap:normal}
  .page .doc .snippet{min-width:0;max-width:100%}
  .page .side a{text-wrap:balance;hyphens:auto}
  .page .dash .table-head{gap:.5em}
  .dash .table-head .subtext{flex:1 1 12em;font-size:.9em}
  .dash .facts>div{padding-block:.71em}
  .dash .ranges button{min-height:42px}
  .dash .stats>div{padding-inline:.8em}
  .page .dash .key-actions{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.2em .85em;padding-bottom:.7em}
  .dash .key-actions details{grid-column:1/-1}
  .page .dash .key-actions button{justify-content:center;min-height:44px;border:1px solid var(--line)}
  :root[data-edition=modern] .dash .key-actions button{border-radius:10px;background:var(--panel)}
  .dash .preferences{grid-template-columns:minmax(0,1fr)}
  .dash .preferences button{min-height:64px;display:flex;align-items:center;padding:.75em;gap:.65rem}
  .dash .preferences button small{margin-inline-start:auto;text-align:end}
  .dash .records summary{gap:.57em;font-size:.94rem}
  .operations .banner{display:grid;grid-template-columns:minmax(0,1fr) auto;row-gap:0}
  .operations .banner :is(code,bdi){grid-column:1;line-height:1.55}
  .operations .banner code{font-size:.84rem;color:var(--soft)}
  .operations .banner button{grid-column:2;grid-row:1/3}
  .operations .banner{padding-block:.42em}
  .operations .dash .facts>div{align-items:baseline;flex-wrap:wrap;gap:.3rem}
  .operations .dash .facts bdi{max-width:100%;margin-inline-start:auto}
  .operations .dash .records article .actions{gap:.5rem}
  .operations .dash .records article .actions>button{flex:1 1 auto}
  :root[data-edition=modern] .operations .dash .records .ops-record{padding:.65em .9em}
  :root[data-edition=modern] input:not(#command),:root[data-edition=modern] .page .quote input.qty{font-size:1rem}
}
@media(max-width:480px) and (min-height:680px){
  .auth{gap:1.3rem;padding-block:1.6rem}
  .auth .auth-art{display:block;width:min(59vw,25dvh)}
  .auth .auth-panel{max-width:390px}
  .auth .auth-panel .tabs{margin-bottom:.9em}
}
@media(max-width:370px){
  .page .pane .dash .stats{grid-template-columns:minmax(0,1fr);padding:0}
  .page .pane .dash .stats>div{grid-column:1;display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:.5em;padding:.8em;border:none;margin:0}
  .page .pane .dash .stats>div+div{border-block-start:1px solid var(--line)}
  :root[data-long=true] .page .pane .side a{grid-column:span 3;padding-inline:.36em}
  :root[data-long=true] .page .pane .side a:last-child{grid-column:1/-1}
  .operations .page .pane .side{display:none}
  .page .codebar{padding:.42em;gap:.2em}
  :root[data-edition=modern] .operations #top select{max-width:34vw;font-size:.86rem;padding-left:.46rem}
  :root[data-edition=modern] .operations #top strong{font-size:.88rem}
  .model-id{gap:.5rem;padding-inline:.7em}
}
@media(prefers-reduced-motion:reduce){
  :root[data-edition=modern] :is(a,button,.model-card),.dash .records summary:before{transition:none}
}
"#;
