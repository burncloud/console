//! Read the live Dioxus distribution once. No request path reaches the filesystem.
use super::{invalid, pack, serve, strip, HeaderMap, HeaderValue, Packed, Response};
use std::{collections::BTreeMap, fs, io, io::Read, path::Path};

#[path = "../../web/node_release.rs"]
mod node_release;

const SETUP: &str = "application/octet-stream";

const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; frame-ancestors 'none'; form-action 'self'; base-uri 'none'; object-src 'none'";
type Files = BTreeMap<String, Packed>;

#[derive(Default, Clone)]
pub(super) struct Site(Files);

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
        "pkg/burn.js" | "start.js" | "preferences.js" | "globe.js" => {
            Some("text/javascript; charset=utf-8")
        }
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

fn executable(buf: &[u8]) -> bool {
    let Some(offset) = buf.get(0x3c..0x40).and_then(|b| b.try_into().ok()) else {
        return false;
    };
    let offset = u32::from_le_bytes(offset) as usize;
    if !buf.starts_with(b"MZ") || offset < 64 {
        return false;
    }
    let Some(pe) = buf.get(offset..).filter(|b| b.len() >= 26) else {
        return false;
    };
    let word = |i: usize| u16::from_le_bytes([pe[i], pe[i + 1]]);
    let sections = usize::from(word(6));
    let optional = usize::from(word(20));
    let flags = word(22);
    let executable_not_dll = flags & 0x2002 == 2;
    pe.starts_with(b"PE\0\0")
        && (1..=96).contains(&sections)
        && executable_not_dll
        && matches!((word(4), word(24)), (0x014c, 0x10b) | (0x8664, 0x20b))
        && optional >= if word(24) == 0x10b { 96 } else { 112 }
        && pe.len() >= 24 + optional + sections * 40
}

fn load_files(
    dir: &Path,
    prefix: &str,
    origin: &str,
    files: &mut Files,
    remaining: &mut u64,
    release: Option<&node_release::Release>,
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
            load_files(
                &item.path(),
                &format!("{name}/"),
                origin,
                files,
                remaining,
                release,
            )?;
            continue;
        }
        if !ty.is_file() || files.len() >= 2048 {
            return Err(invalid());
        }
        if name == "burncloud.live" {
            continue;
        }
        let len = item.metadata()?.len();
        let mime = if name.starts_with("downloads/") {
            let record = release.ok_or_else(invalid)?;
            if record.path() != format!("/{name}") || len != record.bytes {
                return Err(invalid());
            }
            SETUP
        } else {
            kind(&name).ok_or_else(invalid)?
        };
        let limit = if mime == "application/wasm" {
            32 << 20
        } else if mime == SETUP {
            *remaining
        } else {
            4 << 20
        };
        if !(1..=limit.min(*remaining)).contains(&len) {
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
        if mime == "application/wasm" {
            buf = strip::strip_debug(&buf).ok_or_else(invalid)?;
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
        let file = pack(mime, buf);
        if mime == SETUP {
            let record = release.ok_or_else(invalid)?;
            let expected_etag = format!("\"{}\"", record.sha256);
            if file.etag != expected_etag || !executable(&file.raw) {
                return Err(invalid());
            }
        }
        files.insert(format!("/{name}"), file);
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
        let release = node_release::release();
        load_files(root, "", origin, &mut files, &mut budget, release.as_ref())?;
        if release.is_some_and(|r| !files.contains_key(&r.path())) {
            return Err(invalid());
        }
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
            "/globe.js",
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
        Ok(Self(files))
    }

    pub(super) fn get(&self, path: &str, ops: bool, headers: &HeaderMap) -> Option<Response> {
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
        let file = if ops && operator {
            self.0.get(&format!("{clean}.html"))?
        } else {
            let entry = self.0.get(path).or_else(|| self.0.get(&index))?;
            if ops
                && (entry.mime.starts_with("text/html")
                    || entry.mime.starts_with("text/plain")
                    || entry.mime.starts_with("application/xml"))
            {
                return None;
            }
            entry
        };
        let mut res = serve(file, headers, !ops);
        if file.mime == SETUP {
            if ops {
                return None;
            }
            let name = path.strip_prefix("/downloads/node/")?;
            res.headers_mut().insert(
                "content-disposition",
                HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).ok()?,
            );
            res.headers_mut().insert(
                "x-content-type-options",
                HeaderValue::from_static("nosniff"),
            );
        }
        if file.mime.starts_with("text/html") {
            res.headers_mut()
                .insert("content-security-policy", HeaderValue::from_static(POLICY));
            res.headers_mut()
                .insert("referrer-policy", HeaderValue::from_static("same-origin"));
        }
        Some(res)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use axum::{body::Bytes, http::StatusCode};

    fn synthetic_header() -> Vec<u8> {
        let mut bytes = vec![0; 512];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..70].copy_from_slice(&0x8664_u16.to_le_bytes());
        bytes[70] = 1;
        bytes[84] = 240;
        bytes[86] = 2;
        bytes[88..90].copy_from_slice(&0x20b_u16.to_le_bytes());
        bytes
    }

    fn fixture(buf: &[u8]) -> node_release::Release {
        node_release::Release {
            version: "1.2.3".into(),
            bytes: buf.len().try_into().unwrap(),
            sha256: pack(SETUP, buf.to_vec())
                .etag
                .to_str()
                .unwrap()
                .trim_matches('"')
                .into(),
            publisher: "Test fixture".into(),
        }
    }

    #[tokio::test]
    async fn reviewed_setup_is_an_exact_customer_attachment() {
        let root = std::env::temp_dir().join(format!("bc-download-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("downloads/node")).unwrap();
        let bytes = synthetic_header();
        let record = fixture(&bytes);
        let url = record.path();
        let path = root.join(&url[1..]);
        fs::write(&path, &bytes).unwrap();
        let read = |release: Option<&node_release::Release>| {
            let mut files = Files::new();
            let mut budget = 1024;
            load_files(
                &root,
                "",
                "https://example.org",
                &mut files,
                &mut budget,
                release,
            )?;
            Ok::<Site, io::Error>(Site(files))
        };
        assert!(read(None).is_err());
        let site = read(Some(&record)).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("accept-encoding", HeaderValue::from_static("gzip, br"));
        assert!(site.get(&url, true, &headers).is_none());
        assert!(site
            .get("/downloads/node/latest.exe", false, &headers)
            .is_none());
        let response = site.get(&url, false, &headers).unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"],
            "application/octet-stream"
        );
        assert_eq!(response.headers()["content-length"], "512");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(
            response.headers()["content-disposition"],
            "attachment; filename=\"BurnCloud-Node-Setup-1.2.3.exe\""
        );
        assert!(!response.headers().contains_key("content-encoding"));
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(body, bytes);

        let mut changed = bytes.clone();
        changed[511] = 1;
        fs::write(&path, &changed).unwrap();
        assert!(read(Some(&record)).is_err());
        fs::write(&path, &bytes[..511]).unwrap();
        assert!(read(Some(&record)).is_err());
        for fake in [b"<html>error</html>".as_slice(), &bytes[..128]] {
            fs::write(&path, fake).unwrap();
            assert!(read(Some(&fixture(fake))).is_err());
        }
        #[cfg(unix)]
        {
            let target = root.join("social.png");
            fs::write(&target, bytes).unwrap();
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&target, &path).unwrap();
            assert!(read(Some(&record)).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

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
        load_files(&root, "", site, &mut files, &mut budget, None).unwrap();
        fs::remove_dir_all(root).unwrap();
        let expected = format!("{site}/v1 {site}/zh-cn/ https://www.burncloud.com.example/");
        for name in pages {
            assert_eq!(files[&format!("/{name}")].raw, expected.as_bytes());
        }
        assert_eq!(files["/start.js"].raw, sample);
        assert_eq!(files["/brand-credits.txt"].raw, sample);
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
            "pkg/snippets/other/inline0.js",
            "pkg/snippets/dioxus-web/inline0.wasm",
            "config.toml",
        ] {
            assert!(kind(blocked).is_none());
        }
        assert_eq!(kind("globe.js"), Some("text/javascript; charset=utf-8"));
        assert_eq!(kind("pkg/burn.js"), Some("text/javascript; charset=utf-8"));
        assert_eq!(kind("pkg/burn_bg.wasm"), Some("application/wasm"));
        assert_eq!(
            kind("pkg/snippets/dioxus-interpreter-js-abc123/inline0.js"),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(
            kind("pkg/snippets/dioxus-interpreter-js-abc123/src/js/common.js"),
            Some("text/javascript; charset=utf-8")
        );
        assert!(POLICY.contains("'wasm-unsafe-eval'"));
        let mut site = Site::default();
        let headers = HeaderMap::new();
        for key in [
            "/index.html",
            "/zh-cn/console/play/index.html",
            "/ops/index.html",
            "/console/v1/session/index.html",
        ] {
            site.0
                .insert(key.into(), pack("text/html; charset=utf-8", Bytes::new()));
        }
        site.0.insert(
            "/ops.html".into(),
            pack("text/html; charset=utf-8", Bytes::new()),
        );
        assert!(site.get("/ops/", true, &headers).is_some());
        assert!(site.get("/ops.html", false, &headers).is_none());
        assert!(site.get("/ops.html", true, &headers).is_none());
        assert!(site.get("/", true, &headers).is_none());
        for p in ["/", "/zh-cn/console/play", "/zh-cn/console/play/"] {
            let reply = site.get(p, false, &headers).unwrap();
            assert_eq!(reply.headers()["referrer-policy"], "same-origin");
            assert_eq!(reply.headers()["cache-control"], "public, no-cache");
        }
        for p in [
            "/ops/",
            "/console/v1/session/",
            "/zh-cn//console/play",
            "/../",
            "/pkg/other.js",
        ] {
            assert!(site.get(p, false, &headers).is_none());
        }
        let ops = site.get("/ops/", true, &headers).unwrap();
        assert!(ops.headers().get("cache-control").is_none());
        assert!(ops.headers().get("etag").is_none());
    }

    fn leb(out: &mut Vec<u8>, mut value: usize) {
        loop {
            let mut byte = u8::try_from(value & 0x7f).unwrap();
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    fn wasm_with_name() -> Vec<u8> {
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        for (name, payload) in [("name", vec![7; 400]), ("keep", vec![9; 400])] {
            let mut body = Vec::new();
            leb(&mut body, name.len());
            body.extend_from_slice(name.as_bytes());
            body.extend_from_slice(&payload);
            wasm.push(0);
            leb(&mut wasm, body.len());
            wasm.extend(body);
        }
        wasm
    }

    pub(crate) fn write_live_site(root: &Path) -> Vec<u8> {
        fs::create_dir_all(root.join("pkg/snippets/dioxus-interpreter-js-abc123/src/js")).unwrap();
        fs::write(root.join("burncloud.live"), b"live-v1\n").unwrap();
        let html = "<!doctype html><title>BurnCloud</title>";
        for key in [
            "index.html",
            "models/index.html",
            "login/index.html",
            "register/index.html",
            "console/index.html",
            "console/play/index.html",
            "console/profile/index.html",
            "console/keys/index.html",
            "console/usage/index.html",
            "ops.html",
            "docs/index.html",
            "docs/chat/index.html",
            "docs/models/index.html",
            "pricing/index.html",
            "terms/index.html",
            "privacy/index.html",
            "contact/index.html",
        ] {
            let path = root.join(key);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, html).unwrap();
        }
        let script = "export default 1;\n".repeat(20);
        fs::write(root.join("start.js"), &script).unwrap();
        fs::write(root.join("preferences.js"), "export default 1;").unwrap();
        fs::write(root.join("globe.js"), &script).unwrap();
        fs::write(root.join("pkg/burn.js"), "export default 1;").unwrap();
        for snippet in [
            "pkg/snippets/dioxus-interpreter-js-abc123/inline0.js",
            "pkg/snippets/dioxus-interpreter-js-abc123/src/js/common.js",
        ] {
            fs::write(root.join(snippet), "export default 1;").unwrap();
        }
        let wasm = wasm_with_name();
        fs::write(root.join("pkg/burn_bg.wasm"), &wasm).unwrap();
        for css in ["world.css", "modern.css", "terminal.css", "content.css"] {
            fs::write(root.join(css), "body{color:#000}\n".repeat(20)).unwrap();
        }
        wasm
    }

    fn served_javascript(site: &Site, path: &str, headers: &HeaderMap) {
        let reply = site.get(path, false, headers).unwrap();
        assert_eq!(
            reply.headers()["content-type"],
            "text/javascript; charset=utf-8"
        );
    }

    #[test]
    fn live_site_strips_wasm_and_revalidates_public_files() {
        let root = std::env::temp_dir().join(format!("bc-live-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let wasm = write_live_site(&root);
        let site = Site::load(&root, "https://www.burncloud.com").unwrap();
        fs::remove_dir_all(&root).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("accept-encoding", HeaderValue::from_static("gzip, br"));
        let wasm_reply = site.get("/pkg/burn_bg.wasm", false, &headers).unwrap();
        assert_eq!(wasm_reply.headers()["content-type"], "application/wasm");
        assert_eq!(wasm_reply.headers()["cache-control"], "public, no-cache");
        assert_eq!(wasm_reply.headers()["content-encoding"], "gzip");
        let stored = &site.0["/pkg/burn_bg.wasm"].raw;
        assert!(stored.starts_with(b"\0asm\x01\0\0\0"));
        assert!(stored.len() < wasm.len());
        assert!(!stored.windows(4).any(|part| part == b"name"));
        served_javascript(&site, "/pkg/burn.js", &headers);
        served_javascript(&site, "/globe.js", &headers);
        served_javascript(
            &site,
            "/pkg/snippets/dioxus-interpreter-js-abc123/inline0.js",
            &headers,
        );
        served_javascript(
            &site,
            "/pkg/snippets/dioxus-interpreter-js-abc123/src/js/common.js",
            &headers,
        );
        let globe = site.get("/globe.js", false, &headers).unwrap();
        assert_eq!(globe.headers()["content-encoding"], "gzip");
        let script = site.get("/start.js", false, &headers).unwrap();
        assert_eq!(script.headers()["cache-control"], "public, no-cache");
        assert_eq!(script.headers()["content-encoding"], "gzip");
        let page = site.get("/register/", false, &HeaderMap::new()).unwrap();
        assert_eq!(page.headers()["cache-control"], "public, no-cache");
        assert!(page.headers().get("etag").is_some());
        assert_eq!(page.headers()["content-security-policy"], POLICY);
        assert!(POLICY.contains("script-src 'self' 'wasm-unsafe-eval'"));
        let mut cached = HeaderMap::new();
        cached.insert("if-none-match", page.headers()["etag"].clone());
        let fresh = site.get("/register/", false, &cached).unwrap();
        assert_eq!(fresh.status(), StatusCode::NOT_MODIFIED);
        let css = site.get("/world.css", false, &headers).unwrap();
        assert_eq!(css.headers()["content-encoding"], "gzip");
        let ops = site.get("/ops/", true, &headers).unwrap();
        assert!(ops.headers().get("etag").is_none());
    }
}
