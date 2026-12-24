//! Reproducible browser build with a local wasm-bindgen CLI and an external module loader.
#![forbid(unsafe_code)]
mod dioxus;
#[path = "../../../src/assets/strip.rs"]
mod strip;
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Read},
    path::Path,
    process::Command,
};

const INDEX: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>BurnCloud Console</title>
<link rel="stylesheet" href="./console.css">
<script type="module" src="./boot.js"></script>
</head>
<body></body>
</html>
"#;

const STYLE: &str = r"html, body {
  margin: 0;
  width: 100%;
  height: 100%;
  background: #0c1423;
  color: #e0e9f5;
  overflow: hidden;
}
pre {
  margin: 0;
  font: 16px/normal ui-monospace, Menlo, Consolas, 'DejaVu Sans Mono', monospace;
  white-space: pre;
  font-variant-ligatures: none;
}
pre > span {
  display: inline-block;
  width: 10px !important;
  height: 20px;
  line-height: 20px;
  overflow: visible;
  white-space: pre;
  vertical-align: top;
}
#grid { width: max-content; }
html[data-paused] #grid { visibility: hidden; }
";

const BOOT: &str = "import init from './console.js';\nawait init();\n";

fn run(command: &mut Command, context: &str) -> io::Result<Vec<u8>> {
    let result = command.output()?;
    if result.status.success() {
        Ok(result.stdout)
    } else {
        Err(io::Error::other(format!(
            "{context}: {}",
            String::from_utf8_lossy(&result.stderr)
        )))
    }
}

fn build(
    root: &Path,
    output: &Path,
    module: &str,
    mut execute: impl FnMut(&mut Command, &str) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    let version = execute(
        Command::new("wasm-bindgen").arg("--version"),
        "wasm-bindgen CLI 0.2.130 is required",
    )?;
    if String::from_utf8_lossy(&version).trim() != "wasm-bindgen 0.2.130" {
        return Err(io::Error::other("expected wasm-bindgen CLI 0.2.130"));
    }
    let target = root.join("target");
    execute(
        Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(root)
            .args([
                "build",
                "--locked",
                "--release",
                "--lib",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
            ])
            .arg(&target),
        "WASM compilation failed",
    )?;
    execute(
        Command::new("wasm-bindgen")
            .arg(target.join("wasm32-unknown-unknown/release").join(module))
            .args([
                "--target",
                "web",
                "--no-typescript",
                "--out-name",
                "console",
                "--out-dir",
            ])
            .arg(output),
        "binding generation failed",
    )?;
    Ok(())
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid Console build")
}

fn read_sized(input: impl Read, size: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(size + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).ok() != Some(size) {
        return Err(invalid());
    }
    Ok(bytes)
}

fn read(root: &Path, name: &str) -> io::Result<Vec<u8>> {
    let path = root.join(name);
    let limit = if name == "console_bg.wasm" {
        32 << 20
    } else {
        2 << 20
    };
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > limit {
        return Err(invalid());
    }
    let bytes = read_sized(fs::File::open(path)?, metadata.len())?;
    if name == "console_bg.wasm" {
        if !bytes.starts_with(b"\0asm\x01\0\0\0") || bytes.len() <= 8 {
            return Err(invalid());
        }
    } else if std::str::from_utf8(&bytes).is_err() {
        return Err(invalid());
    }
    Ok(bytes)
}

fn package(input: &Path, output: &Path) -> io::Result<()> {
    for name in ["console.js", "console_bg.wasm"] {
        let bytes = read(input, name)?;
        if input != output {
            fs::write(output.join(name), bytes)?;
        }
    }
    fs::write(output.join("index.html"), INDEX)?;
    fs::write(output.join("boot.js"), BOOT)?;
    fs::write(output.join("console.css"), STYLE)?;
    Ok(())
}

fn publish(
    args: &[OsString],
    execute: impl FnMut(&mut Command, &str) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    let (root, module) = match args {
        [path] if Path::new(path).join("web/dioxus/Cargo.toml").is_file() => {
            return dioxus::publish(Path::new(path), false, execute)
        }
        [mode, path] if mode == "--web" || mode == "--preview" => {
            return dioxus::publish(Path::new(path), mode == "--preview", execute)
        }
        [mode, path] if mode == "--package" => (path, None),
        [mode, path] if mode == "--console" => (path, Some("burncloud_console.wasm")),
        [path] if path != "--package" && path != "--console" => {
            (path, Some("burncloud_console_web.wasm"))
        }
        _ => return Err(io::Error::other(
            "usage: burncloud-console-build [--web | --preview | --console | --package] DIRECTORY",
        )),
    };
    let root = Path::new(root).canonicalize()?;
    let destination = if module == Some("burncloud_console.wasm") {
        root.join("web")
    } else {
        root.clone()
    };
    let output = destination.join("dist");
    if output.try_exists()? {
        return Err(io::Error::other(
            "move the previous dist directory before rebuilding",
        ));
    }
    let staging = destination.join(format!(".dist-{}", std::process::id()));
    fs::create_dir(&staging)?;
    let result = if let Some(module) = module {
        build(&root, &staging, module, execute).and_then(|()| package(&staging, &staging))
    } else {
        package(&root, &staging)
    }
    .and_then(|()| fs::rename(&staging, &output));
    if result.is_err() {
        fs::remove_dir_all(staging)?;
    }
    result
}

fn main() -> io::Result<()> {
    publish(&env::args_os().skip(1).collect::<Vec<_>>(), run)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    #[test]
    fn local_external_loader_and_system_fonts_only() {
        assert!(INDEX.contains("src=\"./boot.js\"></script>"));
        assert!(INDEX.contains("href=\"./console.css\""));
        assert_eq!(INDEX.matches("<script").count(), 1);
        assert!(INDEX.contains("<body></body>"));
        assert!(STYLE.contains("width: 10px"));
        assert!(STYLE.contains("html[data-paused] #grid"));
        assert!(!STYLE.contains("url("));
        assert!(!INDEX.contains("https:"));
        assert!(BOOT.contains("import init from './console.js'"));
        assert!(!BOOT.contains("fetch("));
    }

    const WASM: &[u8] = b"\0asm\x01\0\0\0\0\x01\0";
    const JS: &str = "export default async function init() {}";

    struct Project(PathBuf);

    impl Project {
        fn new(label: &str) -> Self {
            let root = env::temp_dir().join(format!("bc-console-{label}-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }

        fn check(&self) {
            let dist = self.0.join("dist");
            assert_eq!(fs::read_dir(&dist).unwrap().count(), 5);
            assert_eq!(fs::read_to_string(dist.join("index.html")).unwrap(), INDEX);
            assert_eq!(fs::read_to_string(dist.join("boot.js")).unwrap(), BOOT);
            assert_eq!(fs::read_to_string(dist.join("console.css")).unwrap(), STYLE);
            assert_eq!(fs::read_to_string(dist.join("console.js")).unwrap(), JS);
            assert_eq!(fs::read(dist.join("console_bg.wasm")).unwrap(), WASM);
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn command_checks_exit_status_and_retains_diagnostics() {
        let output = run(Command::new("rustc").arg("--version"), "rustc").unwrap();
        assert!(output.starts_with(b"rustc "));
        let fail = run(
            Command::new("rustc").arg("--invalid-bc-flag"),
            "bad arguments",
        )
        .unwrap_err();
        assert!(fail.to_string().starts_with("bad arguments: "));
    }

    #[test]
    fn prebuilt_pair_is_validated_before_publication() {
        let root = Project::new("pair");
        let args = ["--package".into(), root.0.clone().into_os_string()];
        let js = root.0.join("console.js");
        let wasm = root.0.join("console_bg.wasm");
        fs::write(&js, JS).unwrap();
        assert!(publish(&args, run).is_err());
        for bytes in [b"not wasm!".as_slice(), &WASM[..8], b""] {
            fs::write(&wasm, bytes).unwrap();
            assert_eq!(
                publish(&args, run).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
        }
        fs::write(&wasm, WASM).unwrap();
        for bytes in [b"".as_slice(), b"\xff"] {
            fs::write(&js, bytes).unwrap();
            assert_eq!(
                publish(&args, run).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
        }
        fs::write(&js, JS).unwrap();
        assert!(publish(&["--unexpected".into(), args[1].clone()], run).is_err());
        fs::write(root.0.join("other.txt"), "ignore").unwrap();
        publish(&args, |_, _| panic!("unexpected tool invocation")).unwrap();
        root.check();
        fs::write(js, "changed").unwrap();
        assert!(publish(&args, run).is_err());
        root.check();
    }

    #[test]
    fn rejects_changing_files_and_enforces_both_size_limits() {
        assert!(read_sized(b"abc".as_slice(), 2).is_err());
        assert!(read_sized(b"abc".as_slice(), 4).is_err());
        assert_eq!(read_sized(b"abc".as_slice(), 3).unwrap(), b"abc");
        let root = Project::new("sizes");
        for (name, size, prefix) in [
            ("console.js", 2 << 20, JS.as_bytes()),
            ("console_bg.wasm", 32 << 20, WASM),
        ] {
            let path = root.0.join(name);
            fs::create_dir(&path).unwrap();
            assert_eq!(
                read(&root.0, name).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            fs::remove_dir(&path).unwrap();
            fs::write(&path, prefix).unwrap();
            let file = fs::OpenOptions::new().write(true).open(path).unwrap();
            file.set_len(size).unwrap();
            assert_eq!(
                read(&root.0, name).unwrap().len(),
                usize::try_from(size).unwrap()
            );
            file.set_len(size + 1).unwrap();
            assert_eq!(
                read(&root.0, name).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn console_build_publishes_the_root_library_in_web_dist() {
        let root = Project::new("console");
        let web = root.0.join("web");
        fs::create_dir(&web).unwrap();
        let args = ["--console".into(), root.0.clone().into_os_string()];
        let mut calls = 0;
        publish(&args, |command, _| {
            calls += 1;
            match calls {
                1 => return Ok(b"wasm-bindgen 0.2.130".to_vec()),
                2 => assert_eq!(command.get_current_dir(), Some(root.0.as_path())),
                3 => {
                    let args = command.get_args().collect::<Vec<_>>();
                    assert_eq!(
                        args[0],
                        root.0
                            .join("target/wasm32-unknown-unknown/release/burncloud_console.wasm")
                    );
                    let staging = Path::new(args[7]);
                    assert_eq!(staging.parent(), Some(web.as_path()));
                    fs::write(staging.join("console.js"), JS)?;
                    fs::write(staging.join("console_bg.wasm"), WASM)?;
                }
                _ => panic!("unexpected build step"),
            }
            Ok(Vec::new())
        })
        .unwrap();
        assert_eq!(calls, 3);
        assert!(!root.0.join("dist").exists());
        Project(web).check();
    }

    #[test]
    fn generated_bindings_use_a_locked_build_and_exact_cli_version() {
        let root = Project::new("generated");
        let args = [root.0.clone().into_os_string()];
        assert!(publish(&args, |_, _| Ok(b"wasm-bindgen 0.2.129".to_vec())).is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        for stage in 1..=3 {
            let mut calls = 0;
            let result = publish(&args, |_, _| {
                calls += 1;
                if calls == stage {
                    return Err(io::Error::other("tool failed"));
                }
                Ok(b"wasm-bindgen 0.2.130".to_vec())
            });
            assert_eq!(result.unwrap_err().to_string(), "tool failed");
            assert_eq!(calls, stage);
            assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        }
        let mut calls = 0;
        publish(&args, |command, _| {
            calls += 1;
            let args = command.get_args().collect::<Vec<_>>();
            match calls {
                1 => {
                    assert_eq!(command.get_program(), "wasm-bindgen");
                    assert_eq!(args, ["--version"]);
                    Ok(b"wasm-bindgen 0.2.130\n".to_vec())
                }
                2 => {
                    assert_eq!(command.get_current_dir(), Some(root.0.as_path()));
                    assert_eq!(
                        args[..7],
                        [
                            "build",
                            "--locked",
                            "--release",
                            "--lib",
                            "--target",
                            "wasm32-unknown-unknown",
                            "--target-dir"
                        ]
                    );
                    assert_eq!(args[7], root.0.join("target"));
                    Ok(Vec::new())
                }
                3 => {
                    assert_eq!(command.get_program(), "wasm-bindgen");
                    assert_eq!(
                        args[0],
                        root.0.join(
                            "target/wasm32-unknown-unknown/release/burncloud_console_web.wasm"
                        )
                    );
                    assert_eq!(
                        args[1..7],
                        [
                            "--target",
                            "web",
                            "--no-typescript",
                            "--out-name",
                            "console",
                            "--out-dir"
                        ]
                    );
                    let path = Path::new(args[7]);
                    assert_eq!(path.parent(), Some(root.0.as_path()));
                    assert!(!root.0.join("dist").exists());
                    fs::write(path.join("console.js"), JS)?;
                    fs::write(path.join("console_bg.wasm"), WASM)?;
                    Ok(Vec::new())
                }
                _ => panic!("unexpected build step"),
            }
        })
        .unwrap();
        assert_eq!(calls, 3);
        root.check();
    }
}
