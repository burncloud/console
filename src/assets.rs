//! Serve verified production Dioxus or legacy terminal distributions.
mod site;
use axum::{body::Bytes, http::HeaderValue, response::Response};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};

const MODULE: &str = "console_bg.wasm";
const FILES: [(&str, &str); 5] = [
    ("index.html", "text/html; charset=utf-8"),
    ("boot.js", "text/javascript; charset=utf-8"),
    ("console.js", "text/javascript; charset=utf-8"),
    ("console.css", "text/css; charset=utf-8"),
    (MODULE, "application/wasm"),
];
const PAGE_POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; img-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'";

#[derive(Default, Clone)]
pub(crate) struct Assets(
    BTreeMap<&'static str, (&'static str, Bytes)>,
    Option<site::Site>,
);

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid Console build")
}

fn read(root: &Path, name: &str) -> io::Result<Bytes> {
    let path = root.join(name);
    let limit = if name == MODULE { 32 << 20 } else { 2 << 20 };
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > limit {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).ok() != Some(metadata.len()) {
        return Err(invalid());
    }
    if name == MODULE {
        if !bytes.starts_with(b"\0asm\x01\0\0\0") || bytes.len() <= 8 {
            return Err(invalid());
        }
    } else if std::str::from_utf8(&bytes).is_err() {
        return Err(invalid());
    }
    Ok(bytes.into())
}

impl Assets {
    pub(crate) fn load(root: Option<&Path>, origin: &str) -> io::Result<Self> {
        let mut files = BTreeMap::new();
        if let Some(root) = root {
            if !root.is_absolute() || !root.symlink_metadata()?.is_dir() {
                return Err(invalid());
            }
            if root.join("burncloud.live").try_exists()? {
                return Ok(Self(files, Some(site::Site::load(root, origin)?)));
            }
            for (name, mime) in FILES {
                files.insert(name, (mime, read(root, name)?));
            }
        }
        Ok(Self(files, None))
    }

    pub(crate) fn page(&self, path: &str, ops: bool, origin: &str) -> Option<Response> {
        self.1.as_ref()?.get(path, ops, origin)
    }
    pub(crate) fn get(&self, path: &str, ops: bool) -> Option<Response> {
        let prefix = if ops { "/ops/" } else { "/console/" };
        let name = match path.strip_prefix(prefix)? {
            "" => "index.html",
            file => file,
        };
        let (mime, bytes) = self.0.get(name)?;
        let mut response = Response::new(bytes.clone().into());
        response
            .headers_mut()
            .insert("content-type", HeaderValue::from_static(mime));
        if name == "index.html" {
            response.headers_mut().insert(
                "content-security-policy",
                HeaderValue::from_static(PAGE_POLICY),
            );
        }
        Some(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_paths_serve_preloaded_bytes() {
        assert!(Assets::load(None, "https://example.org")
            .unwrap()
            .get("/console/", false)
            .is_none());
        let mut assets = Assets::default();
        for (name, mime) in FILES {
            assets.0.insert(name, (mime, Bytes::new()));
            let res = assets.get(&format!("/console/{name}"), false).unwrap();
            assert_eq!(res.headers()["content-type"], mime);
        }
        let home = assets.get("/console/", false).unwrap();
        assert_eq!(home.headers()["content-security-policy"], PAGE_POLICY);
        for other in [
            "/",
            "/ops/",
            "/console/../Cargo.toml",
            "/console/%2Findex.html",
            "/console//index.html",
            "/console/other.js",
            "/console/v1/session",
        ] {
            assert!(assets.get(other, false).is_none());
        }
    }

    #[test]
    fn operators_never_mount_the_customer_root_or_api() {
        let mut assets = Assets::default();
        for (name, mime) in FILES {
            assets.0.insert(name, (mime, Bytes::new()));
            let path = format!("/ops/{name}");
            let res = assets.get(&path, true).unwrap();
            assert_eq!(res.headers()["content-type"], mime);
            assert!(assets.get(&path, false).is_none());
            assert!(assets.get(&format!("/console/{name}"), true).is_none());
        }
        let res = assets.get("/ops/", true).unwrap();
        assert_eq!(res.headers()["content-security-policy"], PAGE_POLICY);
        for path in [
            "/console/",
            "/ops/v1/session",
            "/ops/../boot.js",
            "/ops//index.html",
        ] {
            assert!(assets.get(path, true).is_none());
        }
        assert!(Assets::load(None, "https://example.org")
            .unwrap()
            .get("/ops/", true)
            .is_none());
    }

    #[test]
    fn reject_relative_partial_or_invalid_builds() {
        assert!(Assets::load(Some(Path::new(".")), "https://example.org").is_err());
        let root = std::env::temp_dir().join(format!("bc-assets-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert!(Assets::load(Some(&root), "https://example.org").is_err());
        fs::write(root.join(MODULE), b"invalid module").unwrap();
        assert!(read(&root, MODULE).is_err());
        fs::remove_file(root.join(MODULE)).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
