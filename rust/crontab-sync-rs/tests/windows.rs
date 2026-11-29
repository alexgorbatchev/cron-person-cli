#![cfg(windows)]
use crontab_rs::native::SystemCrontab;
use crontab_sync_rs::sync;
use std::{fs, path::Path};
use store_rs::store::Store;

fn system(directory: &Path) -> SystemCrontab {
    let mut system = SystemCrontab::inherited().expect("invocation");
    system.directory = directory.into();
    system.environment.retain(|key, _| {
        !["PATH", "PATHEXT", "NoDefaultCurrentDirectoryInExePath"]
            .iter()
            .any(|name| key.to_string_lossy().eq_ignore_ascii_case(name))
    });
    system
        .environment
        .insert("PATH".into(), directory.as_os_str().into());
    system
        .environment
        .insert("NoDefaultCurrentDirectoryInExePath".into(), "1".into());
    system
}

#[test]
fn preview_is_portable_and_system_operations_retain_native_lookup_failures() {
    let root = tempfile::tempdir().expect("fixture");
    let store = Store::new(root.path().join("state/allowed.json")).expect("store");
    let project = root.path().join("project");
    fs::create_dir(&project).expect("project");
    fs::write(project.join(".cronrc"), b"@daily echo portable\n").expect("schedule");
    store.allow(&project).expect("approval");
    let bin = root.path().join("cron-person.exe");
    let config = root.path().join("config.json");
    let preview = sync::preview(&store, &bin, &config).expect("portable snapshot preview");
    assert_eq!(preview.scheduled, 1);
    assert!(preview.skipped.is_empty());
    assert!(
        preview
            .block
            .windows(b"echo portable".len())
            .any(|value| value == b"echo portable")
    );
    fs::write(root.path().join("crontab"), b"#!/bin/sh\nexit 0\n").expect("extensionless fixture");
    let system = system(root.path());
    let synced = sync::sync(&store, &bin, &config, &system).expect_err("actual Windows lookup");
    assert_eq!(synced.error_bytes(), b"reading system crontab (crontab -l): exec: \"crontab\": executable file not found in %PATH%: ");
    assert!(
        store
            .path()
            .parent()
            .expect("state parent")
            .join("crontab.lock")
            .is_file()
    );
    let uninstalled = sync::uninstall(store.path().parent().expect("state parent"), &system)
        .expect_err("portable uninstall reaches actual Windows lookup");
    assert_eq!(uninstalled.error_bytes(), synced.error_bytes());
}

#[test]
fn a_file_instead_of_the_state_directory_fails_before_spawning() {
    let root = tempfile::tempdir().expect("fixture");
    let state = root.path().join("state");
    fs::write(&state, b"blocked").expect("blocking file");
    let error = sync::uninstall(&state, &system(root.path())).expect_err("not a directory");
    assert_eq!(error.raw_os_error(), Some(3));
    assert!(
        error
            .error_bytes()
            .starts_with(b"locking crontab updates: mkdir ")
    );
    assert!(!state.join("crontab.lock").exists());
}

#[cfg(feature = "bridge")]
#[test]
fn fixture_current_directory_failure_keeps_operation_and_normalizes_only_the_root() {
    let error =
        crontab_sync_rs::port::scenario(r#"{"operation":"generate","cwd_gone":true}"#.into())
            .expect_err("Windows cannot remove its current working directory");
    assert!(error.starts_with("remove {ROOT}\\gone: "), "{error}");
    assert!(!error.contains("crontab-sync-rust-"), "{error}");
    assert!(!error.contains("(os error"), "{error}");
}
