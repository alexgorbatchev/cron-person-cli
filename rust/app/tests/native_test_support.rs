//! Guard the oracle/fallback separation used by the real CLI comparisons.

#[path = "support/native.rs"]
mod native_support;

use std::{fs, io, process::Command};

#[test]
fn absent_and_empty_receipts_are_native_but_nonempty_receipts_are_not() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let receipt = root.path().join("fallback.log");
    assert!(native_support::receipt_is_empty(&receipt)?);
    fs::write(&receipt, b"")?;
    assert!(native_support::receipt_is_empty(&receipt)?);
    fs::write(&receipt, b"actual fallback invocation\n")?;
    assert!(!native_support::receipt_is_empty(&receipt)?);
    Ok(())
}

#[test]
fn receipt_io_failures_are_not_absence() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let receipt = root.path().join("fallback.log");
    fs::create_dir(&receipt)?;
    assert!(native_support::receipt_is_empty(&receipt).is_err());
    assert!(native_support::clear_receipt(&receipt).is_err());
    assert!(receipt.is_dir());
    Ok(())
}

#[test]
fn receipt_cleanup_accepts_only_missing_or_removed_files() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let receipt = root.path().join("fallback.log");
    native_support::clear_receipt(&receipt)?;
    fs::write(&receipt, b"")?;
    native_support::clear_receipt(&receipt)?;
    assert!(!receipt.try_exists()?);
    Ok(())
}

#[test]
fn native_child_receives_an_owned_missing_path() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let receipt = root.path().join("fallback.log");
    let missing = root.path().join("fallback.missing-go-reference");
    let mut command = Command::new("unused-command-not-executed");
    native_support::forbid_fallback(&mut command, &receipt);
    let value = command
        .get_envs()
        .find(|(key, _)| *key == "CRON_PERSON_GO_REFERENCE")
        .expect("native child fallback variable")
        .1;
    assert_eq!(value, Some(missing.as_os_str()));
    assert!(!missing.try_exists()?);
    Ok(())
}

#[test]
fn occupied_fallback_guard_path_fails_instead_of_executing_it() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let receipt = root.path().join("fallback.log");
    fs::write(receipt.with_extension("missing-go-reference"), b"occupied")?;
    assert!(
        std::panic::catch_unwind(|| {
            native_support::forbid_fallback(&mut Command::new("unused"), &receipt);
        })
        .is_err()
    );
    Ok(())
}

#[test]
fn missing_required_oracle_is_a_failure() {
    let variable = format!("CRON_PERSON_REQUIRED_ORACLE_ABSENT_{}", std::process::id());
    assert!(std::env::var_os(&variable).is_none());
    assert!(std::panic::catch_unwind(|| native_support::external_reference(&variable)).is_err());
}
