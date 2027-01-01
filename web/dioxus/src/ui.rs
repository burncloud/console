//! Signals, platform events and the web entry point shared with the static renderer.
use crate::catalog::{Call, Popup, Region, State, MODELS};
use dioxus::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = burnBridge)]
    pub fn bridge(kind: &str, value: &str) -> String;
    #[wasm_bindgen(js_namespace = appearance, js_name = set)]
    fn apply_palette(colors: &str);
    #[wasm_bindgen(js_name = browserRegion)]
    fn browser_region() -> String;
}
#[cfg(not(target_arch = "wasm32"))]
pub fn bridge(_kind: &str, _value: &str) -> String {
    String::new()
}
#[cfg(target_arch = "wasm32")]
/// Resolve legacy links with their query and fragment before mounting the application.
pub fn launch() {
    if let Some(window) = web_sys::window() {
        if let Some(path) = window
            .document()
            .and_then(|doc| doc.get_element_by_id("legacy-destination"))
            .and_then(|link| link.get_attribute("href"))
        {
            let location = window.location();
            let search = location.search().unwrap_or_default();
            let hash = location.hash().unwrap_or_default();
            if let Some(dest) = alias_target(&path, &search, &hash) {
                let _ = location.replace(&dest);
            }
            return;
        }
    }
    dioxus_web::launch::launch_cfg(browser, dioxus_web::Config::new());
}

#[cfg(any(target_arch = "wasm32", test))]
fn alias_target(path: &str, search: &str, hash: &str) -> Option<String> {
    (path.starts_with('/')
        && path.ends_with('/')
        && !path.contains("//")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
        && !path.split('/').any(|part| matches!(part, "." | "..")))
    .then(|| format!("{path}{search}{hash}"))
}
#[cfg(target_arch = "wasm32")]
thread_local! {
    static PLACE: std::cell::RefCell<Option<(Signal<usize>, Signal<String>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Switch the mounted page without loading WebAssembly again.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn navigate(locale: usize, route: String) {
    PLACE.with(|slot| {
        if let Some((mut current_locale, mut current_route)) = *slot.borrow() {
            current_locale.set(locale.min(crate::catalog::REGIONS.len().saturating_sub(1)));
            current_route.set(route);
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn browser() -> Element {
    let (start_locale, start_route) = use_hook(|| {
        let mut locale = 0;
        let mut route = String::new();
        if let Some(main) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|doc| doc.get_element_by_id("main"))
        {
            locale = main
                .get_attribute("data-region")
                .and_then(|n| n.parse().ok())
                .unwrap_or_default();
            route = main.get_attribute("data-route").unwrap_or_default();
            main.set_text_content(None);
        }
        (locale, route)
    });
    let locale = use_signal(|| start_locale);
    let route = use_signal(|| start_route);
    use_hook(move || {
        PLACE.with(|slot| *slot.borrow_mut() = Some((locale, route)));
        shortcuts(crate::catalog::REGIONS[locale()]);
    });
    if route() == "ops" && !cfg!(feature = "preview") {
        return rsx! {crate::operator::Desk{locale: locale()}};
    }
    let page = route();
    let selection = crate::market::query("model").unwrap_or_default();
    rsx! {crate::screen::App{key:"{selection}",locale: locale(), route: page}}
}
pub fn amber() -> bool {
    crate::market::query("theme").as_deref() == Some("amber")
}

/// The URL selects the terminal. A temporary green tint never changes other pages or tabs.
pub fn palette(s: &State) {
    if s.classic {
        #[cfg(target_arch = "wasm32")]
        apply_palette(&format!("true,{},{}", s.light, s.green));
    } else {
        bridge("theme", &format!("false,{},false", s.light));
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn without_theme(search: &str) -> String {
    search
        .trim_start_matches('?')
        .split('&')
        .filter(|part| !part.is_empty() && *part != "theme" && !part.starts_with("theme="))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(target_arch = "wasm32")]
fn shortcuts(r: Region) {
    use wasm_bindgen::closure::Closure;
    let Some(window) = web_sys::window() else {
        return;
    };
    let handler = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::own_aborting(
        move |e: web_sys::KeyboardEvent| {
            if e.ctrl_key() || e.meta_key() || e.alt_key() {
                return;
            }
            let route = match e.key().as_str() {
                "F1" => "",
                "F2" => "models",
                "F3" => "pricing",
                "F4" => "docs",
                _ => return,
            };
            e.stop_propagation();
            if amber()
                && web_sys::window()
                    .and_then(|w| w.document())
                    .is_none_or(|doc| doc.get_element_by_id("modal").is_none())
            {
                e.prevent_default();
                go(r, route);
            }
        },
    );
    let _ = window.add_event_listener_with_callback_and_bool(
        "keydown",
        handler.into_js_value().unchecked_ref(),
        true,
    );
}

pub fn automatic(path: &str) {
    #[cfg(target_arch = "wasm32")]
    let code = browser_region();
    #[cfg(target_arch = "wasm32")]
    if let Some(region) = crate::catalog::REGIONS.iter().find(|r| r.code == code) {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.remove_item("bc26:language");
        }
        if let Some(model) = crate::market::query("model") {
            bridge("go", &crate::market::link(*region, path, &model));
        } else {
            go(*region, path);
        }
        return;
    }
    bridge("auto", path);
}

/// Restore the modern light/dark preference, but choose the terminal only from the current URL.
pub fn initial() -> State {
    let opts = bridge("appearance", "");
    let mut model = State {
        email: "demo@example.com".into(),
        gpu: ["8".into(), "24".into()],
        counts: ["1000000".into(), "250000".into()],
        key_name: "Development".into(),
        cached: "0".to_owned(),
        db: if cfg!(feature = "preview") {
            serde_json::from_str(&bridge("load", "")).unwrap_or_default()
        } else {
            crate::catalog::Store::default()
        },
        classic: amber(),
        light: opts.contains('d'),
        green: false,
        day: bridge("filter", ""),
        ..State::default()
    };
    if opts.contains('p') {
        bridge("theme", &format!("false,{},false", model.light));
    }
    if model.classic {
        palette(&model);
    }
    if !cfg!(feature = "preview") {
        model.db.active.clear();
        model.recollect();
        return model;
    }
    model.db.accounts.entry(String::new()).or_insert_with(|| {
        let mut demo = crate::catalog::Account::default();
        for i in 0..22_usize {
            demo.logs.push(Call {
                day: bridge("day", &(i * 7 / 22).to_string()),
                model: [0, 5, 2, 1, 0, 8, 4][i % 7],
                x: 660 + i as u64 * 37,
                y: 140 + (i as u64 * 349) % 710,
                plan: i % 3,
            });
        }
        demo
    });
    model.recollect();
    model
}
#[cfg(target_arch = "wasm32")]
async fn write_clipboard(content: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let clipboard = window.navigator().clipboard();
    if clipboard.is_null() || clipboard.is_undefined() {
        return false;
    }
    wasm_bindgen_futures::JsFuture::from(clipboard.write_text(content))
        .await
        .is_ok()
}
#[cfg(not(target_arch = "wasm32"))]
async fn write_clipboard(_content: &str) -> bool {
    std::future::ready(false).await
}

fn copy(mut st: Signal<State>, label: &'static str, content: String) {
    st.write().status.clear();
    spawn(async move {
        let copied = write_clipboard(&content).await;
        let mut state = st.write();
        if copied {
            state.status = label.into();
        } else {
            state.copy = content;
            state.open(Popup::ManualCopy);
        }
    });
}
pub fn go(r: Region, slug: &str) {
    bridge("go", &r.href(slug));
}
pub fn replace_path(path: &str) {
    if !(path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.location().replace(path);
    }
    #[cfg(not(target_arch = "wasm32"))]
    bridge("go", path);
}
pub fn replace(r: Region, slug: &str) {
    replace_path(&r.href(slug));
}
pub fn execute(st: &mut State, r: Region) {
    let cmd = st.command.clone();
    let mut args = cmd.split_whitespace();
    let verb = args.next().unwrap_or_default();
    match verb {
        "models" | "pricing" | "docs" | "login" | "register" | "console" => go(r, verb),
        "history" => go(r, "console/usage"),
        "gpu" => st.open(Popup::Gpu),
        "modern" if st.classic =>
        {
            #[cfg(target_arch = "wasm32")]
            if let Some(window) = web_sys::window() {
                let location = window.location();
                if let Ok(search) = location.search() {
                    let _ = location.set_search(&without_theme(&search));
                }
            }
        }
        "amber" | "green" if st.classic => {
            st.theme(verb);
            st.command();
        }
        "route" | "model" => {
            if let Some(id) = args.next() {
                let index = if cfg!(feature = "preview") {
                    MODELS.iter().position(|m| m.id == id)
                } else {
                    st.market
                        .offers
                        .as_ref()
                        .and_then(|v| v.iter().position(|m| m.id == id))
                };
                let Some(index) = index else {
                    st.open(Popup::Help);
                    return;
                };
                if args.next().is_some() {
                    st.open(Popup::Help);
                    return;
                }
                if cfg!(feature = "preview") {
                    st.model_choice(index);
                } else {
                    st.market.current = index;
                    st.command();
                }
            }
            if verb == "route" {
                run(st, r);
            }
        }
        _ => st.open(Popup::Help),
    }
}
pub fn run(st: &mut State, r: Region) {
    if !cfg!(feature = "preview") {
        crate::market::play(st, r);
        return;
    }
    st.simulate(1000, 250);
    st.open(Popup::Receipt);
    bridge("scan", "");
}
pub fn now() -> u64 {
    bridge("now", "").parse().unwrap_or_default()
}
pub fn copy_button(
    st: Signal<State>,
    title: &'static str,
    done: &'static str,
    content: String,
) -> Element {
    rsx! {button{class:"link",onclick:move |_|copy(st,done,content.clone()),"{title}"}}
}
pub fn input_button(
    mut st: Signal<State>,
    class: &'static str,
    txt: &'static str,
    popup: Popup,
) -> Element {
    rsx! {button{r#type:"button",class,onclick:move |_|st.write().open(popup),"{txt}"}}
}
pub fn brand(class: &'static str, r: Region) -> Element {
    rsx! {a{class,href:r.href(""),"aria-label":format!("BurnCloud {}",r.w.home),i{class:"brand-image","aria-hidden":"true"} if class=="brand"{span{class:"brand-name","aria-hidden":"true","BurnCloud"}}else{"BurnCloud"}}}
}
pub fn icon(name: &str, extra: &str) -> Element {
    rsx! {svg{class:"bc-icon {extra}",view_box:"0 0 24 24","aria-hidden":"true",fill:"none",stroke:"currentColor",stroke_width:"1.7",stroke_linecap:"round",stroke_linejoin:"round",r#use{href:"/symbols.svg#i-{name}"}}}
}
pub fn mark(i: usize) -> Element {
    let art = MODELS[i].art;
    rsx! {
      svg{class:"sigil classic-sigil",view_box:"0 0 16 16","aria-hidden":"true",fill:"currentColor",r#use{href:"/symbols.svg#pixel-{art}"}}
      svg{class:"sigil modern-sigil art-{art}",view_box:"0 0 24 24","aria-hidden":"true",fill:"currentColor",r#use{href:"/symbols.svg#{art}"}}
    }
}
pub fn selector(mut st: Signal<State>, r: Region, i: usize) -> Element {
    let m = MODELS[i];
    rsx! {button{r#type:"button",class:"selectmodel","aria-label":format!("{} · {}",r.w.choose,m.name),onclick:move |_|st.write().open(Popup::Picker),{mark(i)}span{dir:"ltr","{m.name}"}}}
}
pub fn heading(n: &str, term: &str) -> Element {
    rsx! {div{class:"heading",h1{"{n}"}span{lang:"en","{term}"}}}
}
pub fn active(ok: bool) -> Option<&'static str> {
    ok.then_some("page")
}
pub fn plan_buttons(mut st: Signal<State>, r: Region, selected: usize) -> Element {
    let l = r.w;
    rsx! {div{class:"pick",role:"group","aria-label":l.route,
      for (i,(key,more)) in [("coin",l.cheap),("stable",l.uptime),("gem",l.best)].into_iter().enumerate(){
       button{"aria-pressed":(selected==i).to_string(),onclick:move |_|st.write().choose_plan(i),{icon(key,"new-only")}{r.plan(i)}span{class:"touch-details","{more}"}}
      }
    }}
}

/// Read once at the point of submission. These values never enter URL or reactive state.
#[cfg(target_arch = "wasm32")]
pub fn credentials() -> Option<(String, String)> {
    use wasm_bindgen::JsCast;
    let doc = web_sys::window()?.document()?;
    let input = |id| {
        doc.get_element_by_id(id)?
            .dyn_into::<web_sys::HtmlInputElement>()
            .ok()
    };
    let name = input("username")?;
    let password = input("password")?;
    if !name.report_validity() || !password.report_validity() {
        return None;
    }
    let pair = (name.value(), password.value());
    password.set_value("");
    Some(pair)
}
#[cfg(not(target_arch = "wasm32"))]
pub fn credentials() -> Option<(String, String)> {
    None
}

#[cfg(test)]
mod theme_tests {
    use super::{alias_target, without_theme};

    #[test]
    fn legacy_links_keep_the_theme_and_selected_model_on_this_site() {
        for &region in crate::catalog::REGIONS {
            let path = region.href("docs");
            let search = "?theme=amber&model=example%2Fv1";
            assert_eq!(
                alias_target(&path, search, "#example"),
                Some(format!("{path}{search}#example"))
            );
        }
        for path in [
            "//other/",
            "/../",
            "https://other/",
            "/\\other/",
            "/%2Fother/",
        ] {
            assert!(alias_target(path, "?theme=amber", "").is_none());
        }
    }

    #[test]
    fn modern_keeps_the_model_and_date_without_reencoding() {
        assert_eq!(without_theme("?theme=amber"), "");
        assert_eq!(
            without_theme("?model=x%2Fy&theme=amber&day=2026-12-18"),
            "model=x%2Fy&day=2026-12-18"
        );
        assert_eq!(
            without_theme("?theme=amber&theme=old&theme_id=2&model=theme%3Damber"),
            "theme_id=2&model=theme%3Damber"
        );
    }
}
