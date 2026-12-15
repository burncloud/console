//! Verify the command-line interface without downloading browser dependencies.
use std::process::Command;

#[test]
fn missing_paths_return_a_usage_error() {
    for args in [&[][..], &["--package"][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_burncloud-console-build"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage: burncloud-console-build"));
    }
}
