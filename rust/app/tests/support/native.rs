//! External original-process oracle and native-only subprocess assertions.
// Integration targets compile this shared helper separately and use different
// subsets; an unused helper must not require weakening their Clippy command.
#![allow(dead_code)]

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn reference() -> PathBuf {
    external_reference("CRON_PERSON_TEST_GO_REFERENCE")
}

pub fn external_reference(variable: &str) -> PathBuf {
    let path = PathBuf::from(
        std::env::var_os(variable)
            .unwrap_or_else(|| panic!("set {variable} to the fresh external ordinary-Go oracle")),
    );
    assert!(path.is_absolute(), "{variable} must be an absolute path");
    let metadata = fs::metadata(&path)
        .unwrap_or_else(|error| panic!("required Go oracle {variable} at {path:?}: {error}"));
    assert!(
        metadata.is_file(),
        "{variable} must name a real executable file"
    );
    let physical = path.canonicalize().expect("canonical external Go oracle");
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical staged app root");
    assert!(
        !physical.starts_with(app),
        "{variable} must be external to the Rust app, not a staged Go runtime"
    );
    physical
}

pub fn forbid_fallback(command: &mut Command, receipt: &Path) {
    let missing = receipt.with_extension("missing-go-reference");
    assert!(
        !missing
            .try_exists()
            .expect("inspect owned missing fallback path"),
        "fallback guard must not contain a Go executable: {missing:?}"
    );
    command.env("CRON_PERSON_GO_REFERENCE", missing);
}

pub fn receipt_is_empty(receipt: &Path) -> io::Result<bool> {
    match fs::read(receipt) {
        Ok(bytes) => Ok(bytes.is_empty()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

pub fn clear_receipt(receipt: &Path) -> io::Result<()> {
    match fs::remove_file(receipt) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
