#[test]
#[cfg(target_os = "linux")]
fn mixed_process_durability_and_locking() {
    use std::{path::Path, process::Command};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = tempfile::Builder::new()
        .prefix("rust-store-native-go-")
        .tempdir_in(root.join(".tmp"))
        .unwrap();
    let probe = scratch.path().join("store-go");
    let built = Command::new("go")
        .args(["build", "-o"])
        .arg(&probe)
        .arg("./rust/reference/store-native")
        .env("GOTMPDIR", scratch.path())
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let report = std::env::var_os("CRON_PERSON_STORE_NATIVE_REPORT")
        .unwrap_or_else(|| ".state/rust-store-native-test.json".into());
    let output = Command::new("uv")
        .args([
            "run",
            "--no-project",
            "python",
            "rust/reference/store-native.py",
            "--go",
        ])
        .arg(probe)
        .args(["--rust", env!("CARGO_BIN_EXE_store-probe"), "--report"])
        .arg(report)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
