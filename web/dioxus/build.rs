//! Generate strongly typed labels and check locale parity at compile time.
mod controls;
use std::{collections::BTreeMap, env, fmt::Write as _, fs, io, path::PathBuf};
type Labels = BTreeMap<String, String>;
fn read<T: serde::de::DeserializeOwned>(path: &str) -> io::Result<T> {
    println!("cargo:rerun-if-changed={path}");
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}
fn words(code: &str) -> io::Result<Labels> {
    let mut words: Labels = read(&format!("locales/{code}.json"))?;
    let labels = controls::labels(code)
        .ok_or_else(|| io::Error::other(format!("missing controls: {code}")))?;
    for (name, value) in controls::KEYS.into_iter().zip(labels) {
        words.insert(name.to_owned(), value.to_owned());
    }
    Ok(words)
}
fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=controls.rs");
    let root = PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR"))?);
    let rows: Vec<[String; 7]> = read("src/regions.json")?;
    let base = words("en")?;
    let mut src = String::from("pub struct Words {\n");
    for k in base.keys() {
        writeln!(src, "pub {k}: &'static str,").map_err(io::Error::other)?;
    }
    src.push_str("}\npub static REGIONS:&[Region]=&[\n");
    for [code, tag, name, country, city, lon, lat] in rows {
        let terms = words(&code)?;
        if !terms.keys().eq(base.keys()) || terms.values().any(|v| v.trim().is_empty()) {
            return Err(io::Error::other(format!("incomplete locale: {code}")));
        }
        writeln!(src,"Region{{code:{code:?},tag:{tag:?},name:{name:?},country:{country:?},city:{city:?},position:{:?},w:&Words{{",format!("{lon},{lat}")).map_err(io::Error::other)?;
        for (k, v) in terms {
            writeln!(src, "{k}:{v:?},").map_err(io::Error::other)?;
        }
        src.push_str("}},\n");
    }
    src.push_str("];\n");
    fs::write(root.join("translations.rs"), src)
}
