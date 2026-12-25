//! Serve verified production Dioxus or legacy terminal distributions.
mod site;
#[cfg(test)]
pub(crate) use site::tests::write_live_site;
mod strip;
use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::Response,
};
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
const CACHE: HeaderValue = HeaderValue::from_static("public, no-cache");

#[derive(Clone)]
pub(super) struct Packed {
    pub(super) mime: &'static str,
    pub(super) raw: Bytes,
    gzip: Option<Bytes>,
    etag: HeaderValue,
}

#[derive(Default, Clone)]
pub(crate) struct Assets(BTreeMap<&'static str, Packed>, Option<site::Site>);

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid Console build")
}

fn compressible(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.starts_with("application/wasm")
        || mime.starts_with("application/xml")
        || mime.starts_with("image/svg+xml")
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 0 {
                crc >> 1
            } else {
                (crc >> 1) ^ 0xedb8_8320
            };
        }
    }
    !crc
}

fn gzip(bytes: &[u8]) -> Option<Bytes> {
    let deflated = miniz_oxide::deflate::compress_to_vec(bytes, 9);
    let mut out = Vec::with_capacity(deflated.len().saturating_add(18));
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff]);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc32(bytes).to_le_bytes());
    out.extend_from_slice(&u32::try_from(bytes.len()).ok()?.to_le_bytes());
    (out.len() < bytes.len()).then(|| out.into())
}

fn etag(bytes: &[u8]) -> HeaderValue {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut text = String::from("\"");
    for byte in digest.as_ref() {
        text.push(char::from(b"0123456789abcdef"[usize::from(byte >> 4)]));
        text.push(char::from(b"0123456789abcdef"[usize::from(byte & 0x0f)]));
    }
    text.push('"');
    HeaderValue::from_str(&text).unwrap_or(CACHE)
}

pub(super) fn pack(mime: &'static str, bytes: impl Into<Bytes>) -> Packed {
    let raw = bytes.into();
    let gzip = compressible(mime).then(|| gzip(&raw)).flatten();
    Packed {
        mime,
        etag: etag(&raw),
        raw,
        gzip,
    }
}

fn accepted(headers: &HeaderMap) -> bool {
    let mut gzip = false;
    let Some(value) = headers
        .get("accept-encoding")
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    for item in value.split(',') {
        let mut parts = item.split(';');
        let Some(name) = parts.next() else {
            continue;
        };
        let mut quality = 1.0f32;
        for param in parts {
            if let Some(score) = param
                .trim()
                .strip_prefix("q=")
                .or_else(|| param.trim().strip_prefix("Q="))
            {
                quality = score.parse().unwrap_or(0.0);
            }
        }
        if quality <= 0.0 {
            continue;
        }
        if name.trim().eq_ignore_ascii_case("gzip") {
            gzip = true;
        }
    }
    gzip
}

fn fresh(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let Ok(current) = etag.to_str() else {
        return false;
    };
    headers.get_all("if-none-match").iter().any(|value| {
        value.to_str().is_ok_and(|text| {
            text.split(',').any(|part| {
                let part = part.trim();
                part == "*" || part == current || part.strip_prefix("W/") == Some(current)
            })
        })
    })
}

pub(super) fn serve(file: &Packed, headers: &HeaderMap, cache: bool) -> Response {
    let (encoding, body) = if cache && accepted(headers) {
        file.gzip
            .as_ref()
            .map_or((None, file.raw.clone()), |bytes| {
                (Some("gzip"), bytes.clone())
            })
    } else {
        (None, file.raw.clone())
    };
    let mut response = if cache && fresh(headers, &file.etag) {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        response
    } else {
        let length = body.len();
        let mut response = Response::new(body.into());
        response
            .headers_mut()
            .insert("content-length", length.into());
        response
    };
    response
        .headers_mut()
        .insert("content-type", HeaderValue::from_static(file.mime));
    if cache {
        response.headers_mut().insert("cache-control", CACHE);
        response.headers_mut().insert("etag", file.etag.clone());
        if file.gzip.is_some() {
            response
                .headers_mut()
                .insert("vary", HeaderValue::from_static("Accept-Encoding"));
        }
        if response.status() != StatusCode::NOT_MODIFIED {
            if let Some(encoding) = encoding {
                response
                    .headers_mut()
                    .insert("content-encoding", HeaderValue::from_static(encoding));
            }
        }
    }
    response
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
        bytes = strip::strip_debug(&bytes).ok_or_else(invalid)?;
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
                files.insert(name, pack(mime, read(root, name)?));
            }
        }
        Ok(Self(files, None))
    }

    pub(crate) fn page(&self, path: &str, ops: bool, headers: &HeaderMap) -> Option<Response> {
        self.1.as_ref()?.get(path, ops, headers)
    }
    pub(crate) fn has_page(&self, path: &str, ops: bool) -> bool {
        self.page(path, ops, &HeaderMap::new()).is_some()
    }
    pub(crate) fn get(&self, path: &str, ops: bool, headers: &HeaderMap) -> Option<Response> {
        let prefix = if ops { "/ops/" } else { "/console/" };
        let name = match path.strip_prefix(prefix)? {
            "" => "index.html",
            file => file,
        };
        let file = self.0.get(name)?;
        let mut response = serve(file, headers, !ops);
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

    fn headers() -> HeaderMap {
        HeaderMap::new()
    }

    #[test]
    fn only_explicit_paths_serve_preloaded_bytes() {
        assert!(Assets::load(None, "https://example.org")
            .unwrap()
            .get("/console/", false, &headers())
            .is_none());
        let mut assets = Assets::default();
        for (name, mime) in FILES {
            assets.0.insert(name, pack(mime, Bytes::new()));
            let res = assets
                .get(&format!("/console/{name}"), false, &headers())
                .unwrap();
            assert_eq!(res.headers()["content-type"], mime);
        }
        let home = assets.get("/console/", false, &headers()).unwrap();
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
            assert!(assets.get(other, false, &headers()).is_none());
        }
    }

    #[test]
    fn operators_never_mount_the_customer_root_or_api() {
        let mut assets = Assets::default();
        for (name, mime) in FILES {
            assets.0.insert(name, pack(mime, Bytes::new()));
            let path = format!("/ops/{name}");
            let res = assets.get(&path, true, &headers()).unwrap();
            assert_eq!(res.headers()["content-type"], mime);
            assert!(res.headers().get("etag").is_none());
            assert!(assets.get(&path, false, &headers()).is_none());
            assert!(assets
                .get(&format!("/console/{name}"), true, &headers())
                .is_none());
        }
        let res = assets.get("/ops/", true, &headers()).unwrap();
        assert_eq!(res.headers()["content-security-policy"], PAGE_POLICY);
        for path in [
            "/console/",
            "/ops/v1/session",
            "/ops/../boot.js",
            "/ops//index.html",
        ] {
            assert!(assets.get(path, true, &headers()).is_none());
        }
        assert!(Assets::load(None, "https://example.org")
            .unwrap()
            .get("/ops/", true, &headers())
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

    #[test]
    fn customer_static_files_revalidate_and_compress() {
        let mut assets = Assets::default();
        let body = "console.log('burncloud');\n".repeat(40);
        assets.0.insert(
            "console.js",
            pack("text/javascript; charset=utf-8", body.clone()),
        );
        let plain = assets
            .get("/console/console.js", false, &headers())
            .unwrap();
        assert_eq!(plain.headers()["cache-control"], "public, no-cache");
        assert!(plain.headers().get("etag").is_some());
        let etag = plain.headers()["etag"].clone();
        let mut gzip_headers = HeaderMap::new();
        gzip_headers.insert("accept-encoding", HeaderValue::from_static("gzip, br"));
        let compressed = assets
            .get("/console/console.js", false, &gzip_headers)
            .unwrap();
        assert_eq!(compressed.headers()["content-encoding"], "gzip");
        assert_eq!(compressed.headers()["vary"], "Accept-Encoding");
        let mut cached = HeaderMap::new();
        cached.insert("if-none-match", etag);
        let fresh = assets.get("/console/console.js", false, &cached).unwrap();
        assert_eq!(fresh.status(), StatusCode::NOT_MODIFIED);
        let ops = assets.get("/ops/console.js", true, &gzip_headers).unwrap();
        assert!(ops.headers().get("etag").is_none());
        assert!(ops.headers().get("content-encoding").is_none());
        assert!(ops.headers().get("cache-control").is_none());
    }
}
