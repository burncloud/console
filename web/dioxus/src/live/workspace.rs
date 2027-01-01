use super::{active, icon, Region};
use dioxus::prelude::*;

fn sections(r: Region, route: &str) -> Element {
    rsx! {
        nav{class:"side","aria-label":r.w.console,
            for (i,(slug,name)) in r.sections().into_iter().enumerate(){
                a{href:r.href(slug),"aria-current":active(route==slug),
                    {icon(["overview","play","usage","keys","profile","models"][i],"new-only")}
                    "{name}"
                }
            }
        }
    }
}

pub(super) fn navigation(r: Region, route: &str) -> Element {
    let current = r
        .sections()
        .into_iter()
        .find(|(slug, _)| *slug == route)
        .map_or(r.w.console, |(_, name)| name);
    let switch = match r.code {
        "en" => "Switch section",
        "zh-cn" => "切换页面",
        _ => r.w.menu,
    };
    rsx! {
        div { class:"customer-rail",{sections(r,route)} }
        details { class:"customer-menu",
            summary {
                if route=="console" {span { "{current}" }} else {{icon("overview","new-only")}}
                span { "{switch}" }
            }
            {sections(r,route)}
        }
    }
}

pub(super) fn first_call(r: Region) -> Element {
    let lead = crate::download::text(
        r,
        "No settled requests in this period. To get started, create a key or use an existing one.",
        "所选时段暂无已结算请求。创建密钥或使用已有密钥，即可开始试用。",
    );
    rsx! {
        div { class:"first-call",
            p { "{lead}" }
            div { class:"actions",
                a { class:"link",href:r.href("console/keys"),"{r.w.keys}" }
                a { class:"link",href:r.href("console/play"),"{r.w.play}" }
                a { class:"link",href:r.href("docs"),"{r.w.quick}" }
            }
        }
    }
}

pub(super) const STYLE: &str = r#"
:root .page.customer-space{padding-top:14px;line-height:1.5;overflow-wrap:anywhere}
.customer-bar{display:flex;align-items:center;gap:18px;border-bottom:1px solid var(--line);padding-bottom:12px}
.customer-bar h1{font-size:1.46rem;letter-spacing:0}
.customer-bar .customer-name{min-width:0;display:flex;align-items:center;gap:8px;margin-inline-start:auto;color:var(--body);font-size:.94rem}
.customer-bar .customer-name span{overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
.customer-bar .customer-name .bc-icon{flex:none;color:var(--hi)}
.customer-bar button{font-size:.94rem;min-width:44px;flex:none}
.customer-status{font-size:.95rem;color:var(--hi);margin-top:10px}
.customer-status:empty{display:none}
.customer-space .pane{margin-top:24px;gap:clamp(24px,3vw,48px)}
.customer-space .customer-rail{position:sticky;top:16px}
.customer-space .customer-rail .side{position:static}
.customer-space .customer-menu{display:none}
.customer-space .dash :is(.ranges button,.refresh-view){min-height:44px}
.customer-space .overview-period{display:flex;align-items:center;gap:16px;flex-wrap:wrap;margin-bottom:16px}
.customer-space .overview-period .usage-head{justify-content:flex-start;align-items:baseline;gap:12px;margin:0}
.customer-space .overview-period .ranges{margin:0;margin-inline-start:auto}
.customer-space .overview-period small{font-size:.875rem;font-variant-numeric:tabular-nums}
.customer-space [data-view="console"] .stats{margin:0 0 18px;box-shadow:none}
.customer-space [data-view="console"] .stats small{font-size:.94rem}
.customer-space [data-view="console"] .stats b{font-variant-numeric:tabular-nums;font-size:clamp(1.12rem,1.72vw,1.6rem)}
.customer-space [data-view="console"] .facts{margin-bottom:28px}
.customer-space [data-view="console"] .facts b{font-variant-numeric:tabular-nums;text-align:end}
.customer-space [data-view="console"] h2{font-size:1.2rem;line-height:1.35}
.customer-space [data-view="console"] #topup{display:flex;gap:12px;align-items:end;flex-wrap:wrap;margin:0 0 16px}
.customer-space #topup label{font-size:.94rem;display:grid;gap:6px;flex:1 1 190px;min-width:0;max-width:320px}
.customer-space #topup input{width:100%;min-width:0;font-variant-numeric:tabular-nums}
.customer-space #topup button{min-height:46px;font-size:1rem;max-width:100%;white-space:normal}
.customer-space .first-call{border-inline-start:3px solid var(--hi);padding-inline:16px;margin:22px 0;font-size:1rem}
.customer-space .first-call .actions{gap:4px 20px;flex-wrap:wrap;margin:6px 0 0}
@media(max-width:1020px){
  :root .page.customer-space{padding-top:0}
  .customer-bar{gap:12px;padding:0;border:0}
  .customer-bar h1{font-size:1.05rem}
  .customer-bar .customer-name{font-size:.875rem}
  .customer-bar .customer-name .bc-icon{display:none}
  :root .page.customer-space .pane{display:block;margin-top:0}
  .customer-space .customer-rail{display:none}
  .customer-space .customer-menu{display:block;border:1px solid var(--line);border-radius:9px;padding:0;margin:0 0 12px}
  .customer-menu summary{display:flex;min-height:44px;align-items:center;gap:8px;padding:6px 12px;font-weight:600;color:var(--text)}
  .customer-menu summary span:last-child{margin-inline-start:auto;color:var(--hi);font-size:.92rem}
  .customer-menu summary:after{content:'';border:solid var(--hi);border-width:0 2px 2px 0;width:8px;height:8px;transform:rotate(45deg);margin:0 4px 4px}
  .customer-menu[open] summary:after{transform:rotate(225deg);margin-block:4px 0}
  :root .page.customer-space .customer-menu .side{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));margin:0;padding:6px;border:0;position:static;gap:6px}
  :root .page.customer-space .customer-menu .side a{min-height:44px;grid-column:auto;font-size:.94rem;padding:4px;gap:6px;justify-content:center}
  .customer-space .overview-period{gap:8px;margin-bottom:12px}
}
@media(max-width:600px){
  .customer-space .customer-name{max-width:48%}
  .customer-space .overview-period h2{position:absolute;clip-path:inset(50%);height:1px;width:1px;overflow:hidden}
  .customer-space .overview-period .ranges button{min-width:44px;padding-inline:6px}
  .customer-space .overview-period .ranges{gap:4px}
  .customer-space #topup label{max-width:none}
  .customer-space #topup button{width:100%}
  :root .page.customer-space .overview-period small{font-size:.84rem}
  .customer-space [data-view="console"] .stats b{font-size:1.125rem}
}
"#;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::catalog::REGIONS;

    #[test]
    fn mobile_and_desktop_keep_the_same_localized_sections() {
        for region in &REGIONS[..2] {
            let nav = dioxus_ssr::render_element(navigation(*region, "console/keys"));
            assert_eq!(nav.matches("aria-current=\"page\"").count(), 2);
            for (route, _) in region.sections() {
                let link = format!("href=\"{}\"", region.href(route));
                assert_eq!(nav.matches(&link).count(), 2);
            }
            let intro = dioxus_ssr::render_element(first_call(*region));
            assert!(intro.contains(&region.href("console/play")));
            assert!(intro.contains(&region.href("docs")));
        }
    }
}
