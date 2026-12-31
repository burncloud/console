//! Assemble the customer Dioxus site as static HTML. The browser script is written by the renderer.
use std::{env, ffi::OsString, fs, io, path::Path, process::Command};

pub(super) fn publish(
    root: &Path,
    preview: bool,
    mut execute: impl FnMut(&mut Command, &str) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    let dir = root.canonicalize()?.join("web/dioxus");
    let destination = dir.join(if preview { "preview-dist" } else { "dist" });
    if destination.try_exists()? {
        return Err(io::Error::other(format!(
            "move the previous {} before rebuilding",
            destination.display()
        )));
    }
    let target = env::var_os("CARGO_TARGET_DIR").map_or_else(
        || dir.join("target"),
        |value| {
            env::current_dir()
                .unwrap_or_else(|_| dir.clone())
                .join(value)
        },
    );
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let command = |kind: &str| {
        let mut cmd = Command::new(&cargo);
        cmd.current_dir(&dir)
            .arg(kind)
            .args(["--locked", "--target-dir"])
            .arg(&target);
        if preview {
            cmd.args(["--features", "preview"]);
        }
        cmd
    };
    let version = execute(
        Command::new("wasm-bindgen").arg("--version"),
        "wasm-bindgen CLI is required",
    )?;
    if String::from_utf8_lossy(&version).trim() != "wasm-bindgen 0.2.130" {
        return Err(io::Error::other("expected wasm-bindgen 0.2.130"));
    }
    execute(
        command("build").args([
            "--release",
            "--target",
            "wasm32-unknown-unknown",
            "--bin",
            "burncloud-console-web",
        ]),
        "Dioxus WASM compilation failed",
    )?;
    let staging = dir.join(format!(".dist-{}", std::process::id()));
    fs::create_dir(&staging)?;
    let result = (|| {
        execute(
            command("run").arg("--").arg(&staging),
            "Dioxus server rendering failed",
        )?;
        let pkg = staging.join("pkg");
        execute(
            Command::new("wasm-bindgen")
                .arg(target.join("wasm32-unknown-unknown/release/burncloud-console-web.wasm"))
                .args([
                    "--target",
                    "web",
                    "--no-typescript",
                    "--out-name",
                    "burn",
                    "--out-dir",
                ])
                .arg(&pkg),
            "WASM binding generation failed",
        )?;
        for item in [
            "index.html",
            "register/index.html",
            "zh-cn/index.html",
            "node/index.html",
            "zh-cn/node/index.html",
            "console/nodes/index.html",
            "zh-cn/console/nodes/index.html",
            "docs/node/index.html",
            "zh-cn/docs/node/index.html",
            "sitemap.xml",
            "start.js",
            "preferences.js",
            "pkg/burn.js",
            "pkg/burn_bg.wasm",
        ] {
            if !staging.join(item).is_file() {
                return Err(io::Error::other(format!("missing {item}")));
            }
        }
        if !preview {
            fs::write(staging.join("burncloud.live"), b"live-v1\n")?;
        }
        fs::rename(&staging, &destination)
    })();
    if result.is_err() {
        fs::remove_dir_all(staging)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_wasm_build_does_not_publish() {
        let path = env::temp_dir().join(format!("burncloud-site-test-{}", std::process::id()));
        fs::create_dir_all(path.join("web/dioxus")).unwrap();
        for preview in [false, true] {
            let mut n = 0;
            let result = publish(&path, preview, |cmd, _| {
                n += 1;
                if n == 1 {
                    return Ok(b"wasm-bindgen 0.2.130".to_vec());
                }
                assert_eq!(cmd.get_args().any(|item| item == "preview"), preview);
                Err(io::Error::other("simulated build failure"))
            });
            assert!(result.is_err());
            assert_eq!(n, 2);
            assert_eq!(fs::read_dir(path.join("web/dioxus")).unwrap().count(), 0);
        }
        fs::remove_dir_all(&path).unwrap();
    }
}
