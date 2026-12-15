use super::{parse, random, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::json;
use subtle::ConstantTimeEq;

fn secret() -> String {
    URL_SAFE_NO_PAD.encode(random::<24>().unwrap())
}

fn form(username: &str, password: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"username":username,"password":password})).unwrap()
}

#[test]
fn credentials_are_unambiguous() {
    let password = secret();
    let fields = parse(&form("Person.1-2_3@Example.Com", &password)).unwrap();
    assert_eq!(fields.username, "person.1-2_3@example.com");
    assert!(bool::from(
        fields.password.as_bytes().ct_eq(password.as_bytes())
    ));
    for invalid in ["", "ab", ".abc", "a b", "a/b", "a人b", " abc", "foo\0bar"] {
        assert!(parse(&form(invalid, &password)).is_err());
    }
    for (length, valid) in [(2, false), (3, true), (96, true), (97, false)] {
        assert_eq!(parse(&form(&"x".repeat(length), &password)).is_ok(), valid);
    }
    for (length, valid) in [(9, false), (10, true), (256, true), (257, false)] {
        assert_eq!(parse(&form("person", &"x".repeat(length))).is_ok(), valid);
    }
    assert!(parse(&form("person", &format!("{password}\0"))).is_err());
    assert!(parse(&form("person", &"四".repeat(86))).is_err());
    for extra in [r#""username":"other""#, r#""key":0"#, r#""role":"admin""#] {
        let body = format!(r#"{{"username":"person","password":"{password}",{extra}}}"#);
        assert!(parse(body.as_bytes()).is_err());
    }
    assert!(parse(b"{}").is_err());
    let positional = serde_json::to_vec(&json!(["person", password])).unwrap();
    assert!(parse(&positional).is_err());
    let mut indented = b"\t\n ".to_vec();
    indented.extend(form("person", &password));
    assert!(parse(&indented).is_ok());
}
