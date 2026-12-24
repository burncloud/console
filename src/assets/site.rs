//! Read the live Dioxus distribution once. No request path reaches the filesystem.
use super::{invalid, Bytes, HeaderValue, Response};
use std::{collections::BTreeMap, fs, io, io::Read, path::Path};

const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; frame-ancestors 'none'; form-action 'none'; base-uri 'none'; object-src 'none'";
type Files = BTreeMap<String, (&'static str, Bytes)>;

#[derive(Default, Clone)]
pub(super) struct Site(Files, String);

fn kind(name: &str) -> Option<&'static str> {
    if name.split('/').any(|part| {
        part.is_empty()
            || part.starts_with('.')
            || !part
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
    }) {
        return None;
    }
    if name == "ops.html"
        || name.ends_with("/ops.html")
        || name == "index.html"
        || name.ends_with("/index.html")
        || name == "404.html"
    {
        return Some("text/html; charset=utf-8");
    }
    match name {
        _ if name.starts_with("pkg/snippets/dioxus-")
            && Path::new(name).extension().is_some_and(|v| v == "js") =>
        {
            Some("text/javascript; charset=utf-8")
        }
        "pkg/burn_bg.wasm" => Some("application/wasm"),
        "pkg/burn.js" | "start.js" | "preferences.js" => Some("text/javascript; charset=utf-8"),
        "sitemap.xml" => Some("application/xml; charset=utf-8"),
        "robots.txt" | "llms.txt" | "brand-credits.txt" | "display-licenses.txt" | "OFL.txt" => {
            Some("text/plain; charset=utf-8")
        }
        "social.png" => Some("image/png"),
        _ if name.contains('/') => None,
        _ => match name.rsplit_once('.')?.1 {
            "svg" => Some("image/svg+xml"),
            "css" => Some("text/css; charset=utf-8"),
            "woff" => Some("font/woff"),
            "woff2" => Some("font/woff2"),
            _ => None,
        },
    }
}

fn load_files(
    dir: &Path,
    prefix: &str,
    origin: &str,
    files: &mut Files,
    remaining: &mut u64,
) -> io::Result<()> {
    if prefix.matches('/').count() > 5 {
        return Err(invalid());
    }
    for item in fs::read_dir(dir)? {
        let item = item?;
        let entry = item.file_name().into_string().map_err(|_| invalid())?;
        let name = format!("{prefix}{entry}");
        let ty = item.file_type()?;
        if ty.is_dir() {
            load_files(&item.path(), &format!("{name}/"), origin, files, remaining)?;
            continue;
        }
        if !ty.is_file() || files.len() >= 2048 {
            return Err(invalid());
        }
        if name == "burncloud.live" {
            continue;
        }
        let mime = kind(&name).ok_or_else(invalid)?;
        let limit = if mime == "application/wasm" {
            32 << 20
        } else {
            4 << 20
        };
        let len = item.metadata()?.len();
        if !(1..=limit).contains(&len) {
            return Err(invalid());
        }
        if len > *remaining {
            return Err(invalid());
        }
        let mut buf = Vec::new();
        fs::File::open(item.path())?
            .take(len + 1)
            .read_to_end(&mut buf)?;
        if u64::try_from(buf.len()).ok() != Some(len)
            || (mime == "application/wasm" && (!buf.starts_with(b"\0asm\x01\0\0\0") || len <= 8))
        {
            return Err(invalid());
        }
        if mime.starts_with("text/html")
            || matches!(name.as_str(), "sitemap.xml" | "llms.txt" | "robots.txt")
        {
            let text = std::str::from_utf8(&buf).map_err(|_| invalid())?;
            let placeholder = "https://www.burncloud.com/";
            let growth = (origin.len() + 1).saturating_sub(placeholder.len());
            let size = buf
                .len()
                .saturating_add(text.matches(placeholder).count().saturating_mul(growth));
            if u64::try_from(size).unwrap_or(u64::MAX) > limit.min(*remaining) {
                return Err(invalid());
            }
            buf = text
                .replace(placeholder, &format!("{origin}/"))
                .into_bytes();
        }
        let bytes = u64::try_from(buf.len()).map_err(|_| invalid())?;
        *remaining = remaining.checked_sub(bytes).ok_or_else(invalid)?;
        files.insert(format!("/{name}"), (mime, buf.into()));
    }
    Ok(())
}

impl Site {
    pub(super) fn load(root: &Path, origin: &str) -> io::Result<Self> {
        let marker = root.join("burncloud.live");
        let meta = marker.symlink_metadata()?;
        if !meta.is_file() || meta.len() != 8 || fs::read(marker)? != b"live-v1\n" {
            return Err(invalid());
        }
        let mut files = Files::new();
        let mut budget = 96 << 20;
        load_files(root, "", origin, &mut files, &mut budget)?;
        for key in [
            "/index.html",
            "/models/index.html",
            "/login/index.html",
            "/register/index.html",
            "/console/index.html",
            "/console/play/index.html",
            "/console/profile/index.html",
            "/console/keys/index.html",
            "/console/usage/index.html",
            "/ops.html",
            "/docs/index.html",
            "/docs/chat/index.html",
            "/docs/models/index.html",
            "/pricing/index.html",
            "/start.js",
            "/preferences.js",
            "/pkg/burn.js",
            "/pkg/burn_bg.wasm",
            "/world.css",
            "/modern.css",
            "/terminal.css",
            "/content.css",
        ] {
            if !files.contains_key(key) {
                return Err(invalid());
            }
        }
        Ok(Self(files, origin.to_owned()))
    }

    pub(super) fn get(&self, path: &str, ops: bool, origin: &str) -> Option<Response> {
        if !path.starts_with('/')
            || path.contains("//")
            || path.len() > 256
            || ["/console/v1", "/console/v2", "/ops/v1", "/v1"]
                .iter()
                .any(|p| path.starts_with(p))
        {
            return None;
        }
        let index = format!("{}/index.html", path.trim_end_matches('/'));
        let clean = path.trim_end_matches('/');
        let operator = clean.ends_with("/ops");
        if path.ends_with("/ops.html") || (operator && !ops) {
            return None;
        }
        let (mime, bytes) = if ops && operator {
            self.0.get(&format!("{clean}.html"))?
        } else {
            let entry = self.0.get(path).or_else(|| self.0.get(&index))?;
            if ops
                && (entry.0.starts_with("text/html")
                    || entry.0.starts_with("text/plain")
                    || entry.0.starts_with("application/xml"))
            {
                return None;
            }
            entry
        };
        let body = localize(bytes, mime, &self.1, origin, ops)?;
        let mut res = Response::new(body.into());
        res.headers_mut()
            .insert("content-type", HeaderValue::from_static(mime));
        if mime.starts_with("text/html") {
            res.headers_mut()
                .insert("content-security-policy", HeaderValue::from_static(POLICY));
            res.headers_mut()
                .insert("referrer-policy", HeaderValue::from_static("same-origin"));
        }
        Some(res)
    }
}

fn localize(bytes: &Bytes, mime: &str, stored: &str, origin: &str, ops: bool) -> Option<Bytes> {
    if ops
        || stored.is_empty()
        || origin.is_empty()
        || origin == stored
        || !(mime.starts_with("text/html")
            || mime.starts_with("text/plain")
            || mime.starts_with("application/xml"))
    {
        return Some(bytes.clone());
    }
    let text = std::str::from_utf8(bytes).ok()?;
    Some(Bytes::from(
        text.replace(&format!("{stored}/"), &format!("{origin}/")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn customize_public_urls_at_startup() {
        let root = std::env::temp_dir().join(format!("bc-origins-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let sample = "https://www.burncloud.com/v1 https://www.burncloud.com/zh-cn/ https://www.burncloud.com.example/";
        let pages = ["index.html", "sitemap.xml", "robots.txt", "llms.txt"];
        for name in pages.into_iter().chain(["start.js", "brand-credits.txt"]) {
            fs::write(root.join(name), sample).unwrap();
        }
        let mut files = Files::new();
        let mut budget = 5000;
        let site = "https://gateway.customer.example:9443";
        load_files(&root, "", site, &mut files, &mut budget).unwrap();
        fs::remove_dir_all(root).unwrap();
        let expected = format!("{site}/v1 {site}/zh-cn/ https://www.burncloud.com.example/");
        for name in pages {
            assert_eq!(files[&format!("/{name}")].1, expected.as_bytes());
        }
        assert_eq!(files["/start.js"].1, sample);
        assert_eq!(files["/brand-credits.txt"].1, sample);
        assert_eq!(
            usize::try_from(budget).unwrap() + expected.len() * 4 + sample.len() * 2,
            5000
        );
    }

    #[test]
    fn only_web_types_and_exact_site_routes() {
        for blocked in [
            "../index.html",
            "ops/.config",
            "key.pem",
            "other.js",
            "world/hidden.woff",
            "credentials.json",
            "pkg/other.js",
            "config.toml",
        ] {
            assert!(kind(blocked).is_none());
        }
        let mut site = Site::default();
        for key in [
            "/index.html",
            "/zh-cn/console/play/index.html",
            "/ops/index.html",
            "/console/v1/session/index.html",
        ] {
            site.0
                .insert(key.into(), ("text/html; charset=utf-8", Bytes::new()));
        }
        site.0.insert(
            "/ops.html".into(),
            ("text/html; charset=utf-8", Bytes::new()),
        );
        assert!(site.get("/ops/", true, "").is_some());
        assert!(site.get("/ops.html", false, "").is_none());
        assert!(site.get("/ops.html", true, "").is_none());
        assert!(site.get("/", true, "").is_none());
        for p in ["/", "/zh-cn/console/play", "/zh-cn/console/play/"] {
            let reply = site.get(p, false, "").unwrap();
            assert_eq!(reply.headers()["referrer-policy"], "same-origin");
        }
        for p in [
            "/ops/",
            "/console/v1/session/",
            "/zh-cn//console/play",
            "/../",
            "/pkg/other.js",
        ] {
            assert!(site.get(p, false, "").is_none());
        }
    }

    #[test]
    fn rewrite_public_urls_to_the_request_origin() {
        let page =
            Bytes::from_static(b"<link rel=\"canonical\" href=\"https://www.burncloud.com/\">");
        let mime = "text/html; charset=utf-8";
        let stored = "https://www.burncloud.com";
        assert_eq!(
            localize(&page, mime, stored, "https://burncloud.com", false).unwrap(),
            Bytes::from_static(b"<link rel=\"canonical\" href=\"https://burncloud.com/\">")
        );
        assert_eq!(
            localize(&page, mime, stored, "https://www.burncloud.com", false).unwrap(),
            page
        );
        let mut site = Site(Files::new(), stored.into());
        site.0.insert("/index.html".into(), (mime, page.clone()));
        assert!(site.get("/", false, "https://burncloud.com").is_some());
        assert!(site.get("/", false, "https://www.burncloud.com").is_some());
    }
}
