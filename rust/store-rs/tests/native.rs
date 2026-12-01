#[cfg(target_os = "linux")]
#[path = "support/probe_path.rs"]
mod probe_path;
#[test]
#[cfg(target_os = "linux")]
fn mixed_process_durability_and_locking() {
    use std::{path::PathBuf, process::Command};
    let root = std::env::var_os("CRON_PERSON_TEST_REFERENCE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let scratch = tempfile::Builder::new()
        .prefix("rust-store-native-go-")
        .tempdir()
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
        .map(PathBuf::from)
        .unwrap_or_else(|| scratch.path().join("report.json"));
    let output = Command::new("uv")
        .args([
            "run",
            "--no-project",
            "python",
            "rust/reference/store-native.py",
            "--go",
        ])
        .arg(probe)
        .args(["--rust", probe_path::probe(), "--report"])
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
