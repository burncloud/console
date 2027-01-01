//! The operator replaces `null` only after independent review of the signed
//! Setup. Both the website and the origin compile the same approval record.
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
    pub publisher: String,
}

impl Release {
    #[must_use]
    pub fn path(&self) -> String {
        format!("/downloads/node/BurnCloud-Node-Setup-{}.exe", self.version)
    }
}

fn parse(record: &str) -> Option<Release> {
    let item = serde_json::from_str::<Option<Release>>(record).ok()??;
    let valid = item.version.split('.').count() == 3
        && item
            .version
            .split('.')
            .all(|part| (1..=10).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_digit()))
        && item.bytes > 0
        && item.sha256.len() == 64
        && item
            .sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && (1..=256).contains(&item.publisher.len())
        && item.publisher.trim() == item.publisher
        && !item.publisher.chars().any(char::is_control);
    valid.then_some(item)
}

#[must_use]
pub fn release() -> Option<Release> {
    parse("null")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_reviewed_fixed_paths_are_possible() {
        assert!(parse("null").is_none());
        let sample = json!({
            "version": "1.2.3", "bytes": 1024, "sha256": "a".repeat(64), "publisher": "Fixture"
        });
        assert_eq!(
            parse(&sample.to_string()).unwrap().path(),
            "/downloads/node/BurnCloud-Node-Setup-1.2.3.exe"
        );
        for (name, value) in [
            ("version", json!("latest")),
            ("version", json!("../1.2.3")),
            ("version", json!("1.2.3?key=bad")),
            ("bytes", json!(0)),
            ("publisher", json!(" ")),
            ("sha256", json!("g".repeat(64))),
            ("sha256", json!("a".repeat(63))),
            ("url", json!("https://example.org/file.exe")),
        ] {
            let mut bad = sample.clone();
            bad[name] = value;
            assert!(parse(&bad.to_string()).is_none());
        }
    }
}
