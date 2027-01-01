//! Indexable routes and metadata use the same component tree and locale registry as WASM.
use super::catalog::PUBLIC_ORIGIN as BASE;
use super::{
    catalog::{model_page, unit, Region, MODELS, REGIONS},
    screen::App,
};
use dioxus::prelude::*;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::{fs, io, path::Path};
const PRIVATE: &[&str] = &[
    "login",
    "register",
    "console",
    "console/play",
    "console/usage",
    "console/keys",
    "console/nodes",
    "console/profile",
];

const MISSING_STYLE: &str = r"
                .missing main{max-width:42rem;padding:28px 18px}
                .missing h1{font-size:clamp(1.4rem,4vw,2rem);line-height:1.35}
                .missing p{color:#b8c7de}
                .missing .recovery a{background:#93c2ff;color:#071329;border-radius:8px;margin:6px;padding:12px 18px;font-weight:600}
                .missing nav a{min-height:44px;box-sizing:border-box}
                .missing details{margin-top:24px;border-top:1px solid #42516e}
                .missing summary{padding:14px;cursor:pointer}
            ";

fn description(r: Region, p: &str) -> (String, String) {
    let w = r.w;
    if crate::download::independent(p) {
        let title = if p == "node" {
            crate::download::title(r)
        } else {
            crate::download::guide_title(r)
        };
        return (
            format!("{title} | BurnCloud"),
            crate::download::summary(r).into(),
        );
    }
    if let Some(i) = model_page(p) {
        let m = MODELS[i];
        if !cfg!(feature = "preview") {
            return (
                format!("{} · {} | BurnCloud", m.name, w.models),
                format!("{} · {}. {}", m.name, m.provider, r.description(i)),
            );
        }
        return (
            format!("{} · {} | BurnCloud", m.name, w.models),
            format!(
                "{} · {}. {} {} · {} {} / {} {}",
                m.name,
                m.provider,
                r.description(i),
                w.rate,
                w.input,
                unit(m.input),
                w.output,
                unit(m.output)
            ),
        );
    }
    if let Some((_, n)) = r.topics().into_iter().find(|entry| entry.0 == p) {
        let text = match p {
            "docs/auth" if !cfg!(feature = "preview") => w.auth_help,
            "docs/auth" => w.server,
            "docs/models" => w.available,
            "docs/errors" => w.errors,
            _ => w.chat_help,
        };
        let api = match p {
            "docs/models" => "GET /v1/models",
            "docs/auth" => "Authorization · Bearer",
            "docs/errors" => "400 · 401 · 402 · 404 · 409 · 429 · 502 · 503",
            _ => "POST /v1/chat/completions",
        };
        return (
            format!("{n} · {} | BurnCloud", w.docs),
            format!("{api} · {text}"),
        );
    }
    if let Some((_, title, text)) = r.policies().into_iter().find(|item| item.0 == p) {
        return (format!("{title} | BurnCloud"), text.into());
    }
    let (name, summary) = match p {
        "" => (w.slogan, w.description),
        "models" => (w.models, w.rate),
        "pricing" => (w.pricing, w.disclaimer),
        "login" => (
            w.signin,
            if cfg!(feature = "preview") {
                w.auth_note
            } else {
                w.signin
            },
        ),
        "register" => (
            w.signup,
            if cfg!(feature = "preview") {
                w.auth_note
            } else {
                w.signup
            },
        ),
        _ => (
            r.sections()
                .into_iter()
                .find(|x| x.0 == p)
                .map_or(w.console, |x| x.1),
            if cfg!(feature = "preview") {
                w.demo
            } else {
                w.console
            },
        ),
    };
    let body = if p == "models" {
        format!(
            "{} · {} · {} · {} · {summary}",
            w.search, w.fast, w.code, w.reason
        )
    } else {
        summary.into()
    };
    (format!("{name} | BurnCloud"), body)
}
fn alternates(slug: &str) -> Vec<(&'static str, String)> {
    REGIONS
        .iter()
        .map(|r| (r.tag, format!("{BASE}{}", r.href(slug))))
        .chain([("x-default", format!("{BASE}{}", REGIONS[0].href(slug)))])
        .collect()
}
fn schema(r: Region, p: &str, url: &str, title: &str, desc: &str) -> String {
    let site = format!("{BASE}/#website");
    let org = format!("{BASE}/#organization");
    let mut web = json!({"@type":if p=="models"{"CollectionPage"}else{"WebPage"},"@id":format!("{url}#page"),"name":title,"url":url,"inLanguage":r.tag,"description":desc,"isPartOf":{"@id":site},"publisher":{"@id":org}});
    if !p.is_empty() {
        let mut chain = vec![(r.w.home, format!("{BASE}{}", r.href("")))];
        if p.starts_with("models/") {
            chain.push((r.w.models, format!("{BASE}{}", r.href("models"))));
        }
        if p.starts_with("docs/") {
            chain.push((r.w.docs, format!("{BASE}{}", r.href("docs"))));
        }
        chain.push((title.split(" | ").next().unwrap_or(title), url.into()));
        web["breadcrumb"] = json!({"@type":"BreadcrumbList","itemListElement":chain.iter().enumerate().map(|(i,(name,item))|json!({"@type":"ListItem","position":i+1,"name":name,"item":item})).collect::<Vec<Value>>()});
    }
    if p.starts_with("docs") {
        web["mainEntity"] = json!({"@type":"TechArticle","headline":title,"url":url,"inLanguage":r.tag,"description":desc,"author":{"@id":org}});
    }
    if p == "models" {
        web["mainEntity"] = json!({"@type":"ItemList","numberOfItems":MODELS.len(),"itemListElement":MODELS.iter().enumerate().map(|(i,m)|json!({"@type":"ListItem","position":i+1,"name":m.name,"url":format!("{BASE}{}",r.href(&m.slug()))})).collect::<Vec<Value>>()});
    }
    if let Some(i) = model_page(p) {
        let m = MODELS[i];
        web["mainEntity"] = json!({"@type":"Thing","name":m.name,"identifier":m.id,"url":url,"description":r.description(i)});
    }
    json!({"@context":"https://schema.org","@graph":[
   {"@type":"Organization","@id":org,"name":"BurnCloud","alternateName":"奔云","url":format!("{BASE}/"),"logo":format!("{BASE}/mark.svg")},
   {"@type":"WebSite","@id":site,"name":"BurnCloud","url":format!("{BASE}/"),"publisher":{"@id":org},"inLanguage":REGIONS.iter().map(|r|r.tag).collect::<Vec<&str>>()},
   web
 ]}).to_string().replace('<',"\\u003c")
}
fn metadata(r: Region, p: &str) -> Element {
    let (title, desc) = description(r, p);
    let url = format!("{BASE}{}", r.href(p));
    let private = p == "ops" || PRIVATE.contains(&p);
    let rule = if private {
        "noindex,nofollow,noarchive"
    } else {
        "index,follow,max-image-preview:large"
    };
    let card = if p.starts_with("docs") {
        "article"
    } else {
        "website"
    };
    let locale = if r.code == "zh-tw" {
        "zh_TW".to_string()
    } else {
        r.tag.replace('-', "_")
    };
    let icon = format!("{BASE}/social.png");
    let jsonld = schema(r, p, &url, &title, &desc);
    rsx! {
       title{"{title}"}
       meta{name:"description",content:desc.clone()}
       meta{name:"robots",content:rule}
       link{rel:"canonical",href:url.clone()}
       for (lang,href) in alternates(p){link{rel:"alternate",hreflang:lang,href}}
       if !private{
          meta{property:"og:type",content:card}meta{property:"og:site_name",content:"BurnCloud"}
          meta{property:"og:title",content:title.clone()}meta{property:"og:description",content:desc.clone()}
          meta{property:"og:url",content:url.clone()}meta{property:"og:locale",content:locale}
          meta{property:"og:image",content:icon.clone()}meta{property:"og:image:width",content:"1200"}meta{property:"og:image:height",content:"630"}
          meta{property:"og:image:alt",content:"BurnCloud"}
          meta{name:"twitter:card",content:"summary_large_image"}
          meta{name:"twitter:title",content:title.clone()}meta{name:"twitter:description",content:desc.clone()}
          meta{name:"twitter:image",content:icon}
          script{r#type:"application/ld+json",dangerous_inner_html:jsonld}
       }
    }
}
fn document(index: usize, p: &str) -> Element {
    let r = REGIONS[index];
    let section = if p.is_empty() {
        "home"
    } else {
        p.split('/').next().unwrap_or_default()
    };

    let script_policy="default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'";
    let data = description(r, p).1;
    rsx! {
         head{
             meta{charset:"utf-8"}
             meta{name:"viewport",content:"width=device-width,initial-scale=1,viewport-fit=cover"}
             meta{name:"theme-color",content:"#080e1c"}
             meta{http_equiv:"Content-Security-Policy",content:script_policy}
             {metadata(r,p)}
             link{rel:"icon",r#type:"image/svg+xml",href:"/mark.svg"}
             script{src:"/preferences.js"}
             for file in ["terminal","content","modern","world"]{link{rel:"stylesheet",href:"/{file}.css"}}
             {crate::layout::styles(section)}
             script{r#type:"module",src:"/start.js"}
         }
         body{"data-page":section,
            div{id:"main","data-region":index.to_string(),"data-route":p,
               "data-available":r.w.available,"data-reload":r.w.reload,"data-empty":r.w.empty,
               "data-signin":r.w.sign_error,"data-taken":crate::live::labels::username_taken(r),
               "data-error":r.w.api_error,"data-retry":r.w.retry,"data-login":r.w.login,
               "data-register":r.w.register,"data-logout":r.w.logout,"data-copy":r.w.copy,
               "data-copied":r.w.copied,"data-trial":r.w.trial,"data-estimate":r.w.estimate,
               "data-uncached":r.w.uncached,"data-cached":r.w.cached,"data-output":r.w.output,
               "data-model":r.w.model,"data-rate":r.w.rate,"data-disclaimer":r.w.disclaimer,
               "data-funds":r.w.funds,"data-held":r.w.held,"data-spend":r.w.spend,
               "data-create":r.w.create_key,"data-key":r.w.key_label,"data-message":r.w.message,
               "data-send":r.w.send,"data-refresh":r.w.refresh,"data-pricing":r.w.pricing,
               "data-settings":r.w.settings,"data-charge":crate::live::charge(r),"data-enabled":r.w.enabled,"data-disabled":r.w.disabled,"data-revoked":r.w.revoked,"data-disable":r.w.disable,"data-revoke":r.w.revoke,"data-confirm":r.w.confirm,"data-close":r.w.close,"data-receipt":crate::live::receipt(r),
               if section=="ops"{crate::operator::Desk{locale:index}}else if section=="console" && cfg!(feature="preview"){main{class:"page",h1{"{r.w.console}"}}}
               else{App{locale:index,route:p.to_string()}}
            }
            noscript{
              div{class:"no-script",
                p{"{data}"}
                nav{for (slug,name) in r.navigation(){a{href:r.href(slug),"{name}"}}}
                if section=="console" && !cfg!(feature="preview"){
                  nav{
                    a{href:r.href("login"),"{r.w.login}"}
                    a{href:r.href("register"),"{r.w.register}"}
                  }
                }
                nav{for l in REGIONS{a{href:l.href(p),lang:l.tag,hreflang:l.tag,"{l.name}"}}}
              }
            }
         }
    }
}
fn write_page(out: &Path, route: &str, r: Region, view: Element) -> io::Result<()> {
    let mut dir = out.join(route.trim_matches('/'));
    let file = if route.ends_with("/ops/") {
        dir.pop();
        "ops.html"
    } else {
        "index.html"
    };
    fs::create_dir_all(&dir)?;
    let markup = dioxus_ssr::render_element(view);
    let system = if r.code.starts_with("zh") || matches!(r.code, "ja" | "ko") {
        "cjk"
    } else {
        "latin"
    };
    let narrow = !matches!(r.code, "en" | "zh-cn" | "zh-tw");
    let tag = r.tag;
    let dirn = r.direction();
    let code = r.code;
    let city = r.city;
    let geo = r.position;
    fs::write(dir.join(file),format!("<!doctype html>\n<html lang=\"{tag}\" dir=\"{dirn}\" data-edition=\"modern\" data-color=\"night\" data-script=\"{system}\" data-code=\"{code}\" data-city=\"{city}\" data-geo=\"{geo}\" data-long=\"{narrow}\">{markup}</html>\n"))
}
fn alias(out: &Path, p: &str, dest: &str) -> io::Result<()> {
    let view = rsx! {
        head {
            meta { charset:"utf-8" }
            meta { name:"robots", content:"noindex,follow" }
            link { rel:"canonical", href:"{BASE}{dest}" }
            noscript { meta { http_equiv:"refresh", content:"0;url={dest}" } }
            script { r#type:"module", src:"/start.js" }
            title { "BurnCloud" }
        }
        body { a { id:"legacy-destination", href:dest, "BurnCloud" } }
    };
    write_page(out, p, REGIONS[0], view)
}
pub fn generate(root: &Path, out: &Path) -> io::Result<()> {
    fs::create_dir_all(out)?;
    for file in fs::read_dir(root.join("world"))? {
        let file = file?;
        if file.file_type()?.is_file() {
            fs::copy(file.path(), out.join(file.file_name()))?;
        }
    }
    fs::write(out.join("start.js"), crate::site::SCRIPT)?;
    let coasts = fs::read_to_string(root.join("src/globe/coasts.json"))?;
    fs::write(
        out.join("globe.js"),
        format!("const COASTS={coasts};\n{}", crate::globe::PAINT),
    )?;
    let mut xml=String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n");
    let mut guide=String::from("# BurnCloud\n\n> Multiple AI models through one API. Price examples are indicative. Use the account console for actual charges. Only the preview build simulates playground requests.\n");
    let mut public = vec![String::new(), "models".into(), "pricing".into()];
    public.extend(["node".into(), "docs/node".into()]);
    public.extend(REGIONS[0].policies().map(|x| x.0.to_owned()));
    public.extend(REGIONS[0].topics().map(|x| x.0.to_owned()));
    public.extend(MODELS.map(super::catalog::Model::slug));
    for (i, r) in REGIONS.iter().copied().enumerate() {
        write!(guide, "\n## {} ({})\n\n", r.name, r.tag).map_err(io::Error::other)?;
        for p in &public {
            let path = r.href(p);
            let url = format!("{BASE}{path}");
            let (title, desc) = description(r, p);
            write_page(out, &path, r, document(i, p))?;
            write!(xml, "<url><loc>{url}</loc>").map_err(io::Error::other)?;
            for (lang, href) in alternates(p) {
                write!(
                    xml,
                    "<xhtml:link rel=\"alternate\" hreflang=\"{lang}\" href=\"{href}\"/>"
                )
                .map_err(io::Error::other)?;
            }
            xml.push_str("</url>\n");
            writeln!(guide, "- [{title}]({url}) — {desc}").map_err(io::Error::other)?;
        }
        if !cfg!(feature = "preview") {
            write_page(out, &r.href("ops"), r, document(i, "ops"))?;
        }
        for p in PRIVATE {
            write_page(out, &r.href(p), r, document(i, p))?;
        }
        alias(out, &r.href("docs/start"), &r.href("docs"))?;
    }
    for p in public
        .iter()
        .map(String::as_str)
        .chain(PRIVATE.iter().copied())
    {
        alias(out, &format!("zh/{p}"), &REGIONS[1].href(p))?;
    }
    xml.push_str("</urlset>\n");
    fs::write(out.join("sitemap.xml"), xml)?;
    fs::write(out.join("llms.txt"), guide)?;
    fs::write(out.join("robots.txt"),format!("User-agent: *\nAllow: /\nDisallow: /console/v1/\nDisallow: /ops/\nSitemap: {BASE}/sitemap.xml\n"))?;
    let missing = rsx! {
        head {
            meta { charset:"utf-8" }
            meta { name:"viewport",content:"width=device-width,initial-scale=1" }
            meta { name:"robots",content:"noindex" }
            title { "404 | BurnCloud" }
            link { rel:"stylesheet",href:"/world.css" }
            style { dangerous_inner_html: MISSING_STYLE }
        }
        body { class:"missing", main {
            img { src:"/mark.svg",width:52,height:52,alt:"BurnCloud" }
            h1 { "404 · Page not found" }
            p { lang:"zh-CN","找不到这个页面，请返回首页。" }
            nav { class:"recovery",
                a { href:"/","Back to home" }
                a { href:"/zh-cn/",lang:"zh-CN","返回中文首页" }
            }
            details {
                summary { "Other languages · 其他语言" }
                nav { for l in REGIONS { a { lang:l.tag,dir:l.direction(),href:l.href(""),"{l.name}" } } }
            }
        } }
    };
    fs::write(
        out.join("404.html"),
        format!(
            "<!doctype html><html lang=\"en\">{}</html>",
            dioxus_ssr::render_element(missing)
        ),
    )?;
    verify_pages(out, &public)
}

fn verify_pages(out: &Path, public: &[String]) -> io::Result<()> {
    let sitemap = fs::read_to_string(out.join("sitemap.xml"))?;
    for &region in REGIONS {
        for route in public
            .iter()
            .map(String::as_str)
            .chain(PRIVATE.iter().copied())
        {
            let path = region.href(route);
            let html = fs::read_to_string(out.join(path.trim_matches('/')).join("index.html"))?;
            let private = PRIVATE.contains(&route);
            let alternate = alternates(route).into_iter().all(|(lang, url)| {
                html.contains(&format!(
                    r#"rel="alternate" hreflang="{lang}" href="{url}""#
                ))
            });
            let indexed = sitemap.contains(&format!("<loc>{BASE}{path}</loc>"));
            let noindex = html.contains(r#"name="robots" content="noindex"#);
            if !alternate
                || indexed == private
                || noindex != private
                || !html.contains(&format!(r#"rel="canonical" href="{BASE}{path}""#))
                || !html.contains(&format!(r#"data-route="{route}""#))
                || !html.contains(&format!(r#"lang="{}""#, region.tag))
            {
                return Err(io::Error::other(format!("invalid metadata for {path}")));
            }
            if route == "node" {
                let approved = crate::node_release::release();
                let valid = approved.as_ref().map_or_else(
                    || {
                        html.contains(r#"id="node-unavailable""#)
                            && !html.contains("/downloads/node/")
                    },
                    |file| {
                        html.contains(&format!(r#"href="{}""#, file.path()))
                            && html.contains(&file.sha256)
                            && !html.contains(r#"id="node-unavailable""#)
                    },
                );
                if !valid {
                    return Err(io::Error::other(format!("invalid release on {path}")));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_matches_live_and_preview_content() {
        for &r in REGIONS {
            let auth = description(r, "docs/auth").1;
            let (expected, excluded) = if cfg!(feature = "preview") {
                (r.w.server, r.w.auth_help)
            } else {
                (r.w.auth_help, r.w.server)
            };
            assert!(
                auth.contains(expected) && !auth.contains(excluded),
                "{}",
                r.code
            );
            assert_ne!(r.w.uncached, r.w.cached);
            let pricing = description(r, "pricing").1;
            assert!(
                !pricing.contains("BurnCloud")
                    && !pricing.contains("官网")
                    && !pricing.contains("官網")
            );
        }
    }

    #[test]
    fn ordinary_routes_have_no_terminal_controls() {
        for slug in [
            "",
            "models",
            "pricing",
            "docs/chat",
            "login",
            "register",
            "console",
            "ops",
        ] {
            let html = dioxus_ssr::render_element(document(0, slug));
            assert!(html.contains("<style>"), "{slug}");
            for marker in [
                "id=\"edition\"",
                "id=\"command\"",
                "<kbd",
                "theme=amber",
                "theme=phosphor",
                "class=\"vents\"",
            ] {
                assert!(!html.contains(marker), "{slug} {marker}");
            }
        }
    }

    #[test]
    fn localized_policy_pages_include_copy_footer_and_contact_details() {
        for (index, &region) in REGIONS.iter().enumerate() {
            for (slug, title, text) in region.policies() {
                let html = dioxus_ssr::render_element(document(index, slug));
                let (page, footer) = html.split_once("<footer class=\"site-links\"").unwrap();
                assert!(page.contains(&format!("<h1>{}</h1>", title.replace('&', "&amp;"))));
                assert!(
                    page.contains(&format!("<p>{text}</p>")),
                    "{} {slug}",
                    region.code
                );
                for link in ["terms", "privacy", "contact"] {
                    assert!(footer.contains(&format!("href=\"{}\"", region.href(link))));
                }
                if slug == "contact" {
                    let address = page
                        .split_once("<address")
                        .unwrap()
                        .1
                        .split_once("</address>")
                        .unwrap()
                        .0;
                    for detail in ["BurnCloud Ltd.", "main@burncloud.com", "18825086801"] {
                        assert!(address.contains(detail));
                    }
                    assert!(text.contains("USDT"));
                }
            }
        }
    }

    #[test]
    fn empty_models_and_pricing_keep_a_single_status() {
        if !cfg!(feature = "preview") {
            for slug in ["models", "pricing"] {
                let html = dioxus_ssr::render_element(document(1, slug));
                assert!(html.contains("id=\"catalog-page\""), "{slug}");
                let status = html
                    .split_once("id=\"catalog-status\"")
                    .unwrap()
                    .1
                    .split_once("</p>")
                    .unwrap()
                    .0;
                assert!(status.contains(REGIONS[1].w.catalog_request), "{slug}");
                assert!(status.contains("href=\"/zh-cn/contact/\""), "{slug}");
                assert_eq!(html.matches("id=\"catalog-status\"").count(), 1, "{slug}");
                assert!(
                    !html.contains(&format!("<p class=\"subtext\">{}</p>", REGIONS[1].w.reload)),
                    "{slug}"
                );
                if slug == "pricing" {
                    assert!(
                        html.contains("estimator quote")
                            && html.contains(&format!("<h1>{}</h1>", REGIONS[1].w.pricing))
                            && html.contains(&format!("<h2>{}</h2>", REGIONS[1].w.rate)),
                        "{slug}"
                    );
                }
            }
        }
        let script = crate::site::SCRIPT;
        assert!(script.contains("/pkg/burn.js"));
        assert!(script.contains("navigate("));
        assert!(script.contains("pushState"));
    }

    #[test]
    fn homepage_includes_the_svg_globe_on_first_paint() {
        let html = dioxus_ssr::render_element(document(1, ""));
        assert!(html.contains("id=\"globe\"") && html.contains("hero-wave"));
        assert!(html.contains("world-svg"));
        assert!(html.contains("canvas"));
        assert!(html.contains("id=\"world\""));
        assert!(html.contains("/globe.js"));
        assert!(html.contains("/start.js"));
        assert!(html.contains("BurnCloud"));
        assert!(!html.contains("/pkg/"));
    }

    #[test]
    fn console_noscript_keeps_login_and_register_links() {
        if cfg!(feature = "preview") {
            return;
        }
        let html = dioxus_ssr::render_element(document(1, "console"));
        assert!(html.contains("href=\"/zh-cn/login/\""));
        assert!(html.contains("href=\"/zh-cn/register/\""));
    }
}
