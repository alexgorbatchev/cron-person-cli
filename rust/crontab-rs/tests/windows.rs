#![cfg(windows)]
use crontab_rs::native::SystemCrontab;
use std::{
    ffi::OsString,
    fs,
    path::Path,
    process::{Command, Stdio},
};

fn system(directory: &Path) -> SystemCrontab {
    let mut system = SystemCrontab::inherited().expect("inherited invocation");
    system.directory = directory.into();
    // Windows environment names compare without ASCII case. Remove inherited spellings
    // so every test controls the complete lookup input rather than map iteration order.
    system.environment.retain(|key, _| {
        ![
            "PATH",
            "PATHEXT",
            "GODEBUG",
            "NoDefaultCurrentDirectoryInExePath",
        ]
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

fn direct_spawn_error(executable: &Path, system: &SystemCrontab) -> std::io::Error {
    // These fixtures are non-batch files. Let CreateProcess classify their real
    // contents on this host instead of guessing a processor/format error code.
    let error = Command::new(executable)
        .arg("-l")
        .env_clear()
        .envs(&system.environment)
        .current_dir(&system.directory)
        .stdin(Stdio::null())
        .output()
        .expect_err("direct Windows launch must reject the owned invalid image");
    assert!(
        error.raw_os_error().is_some(),
        "must preserve a Windows error"
    );
    error
}

fn assert_spawn_source(error: &crontab_rs::native::Error, direct: &std::io::Error) {
    let source = error.source.as_ref().expect("Windows spawn source");
    assert_eq!(source.raw_os_error(), direct.raw_os_error());
    assert_eq!(source.kind(), direct.kind());
    assert_eq!(source.to_string(), direct.to_string());
    assert!(
        error.status.is_none(),
        "spawn failure has no child exit status"
    );
}

#[test]
fn extensionless_shell_fixture_is_not_a_windows_executable() {
    let root = tempfile::tempdir().expect("fixture");
    fs::write(root.path().join("crontab"), b"#!/bin/sh\nexit 0\n").expect("shell fixture");
    let error = system(root.path())
        .read()
        .expect_err("PATHEXT lookup rejects extensionless fixture");
    assert_eq!(error.bytes, b"reading system crontab (crontab -l): exec: \"crontab\": executable file not found in %PATH%: ");
    assert!(error.source.is_none());
    assert!(error.status.is_none());
}

#[test]
fn native_child_failure_preserves_actual_status_and_stderr() {
    let root = tempfile::tempdir().expect("fixture");
    let executable = root.path().join("crontab.exe");
    // A real PE executable exercises CreateProcess and pipe collection. The test
    // harness rejects -l before it executes tests, so no recursive suite is started.
    fs::copy(
        std::env::current_exe().expect("test executable"),
        &executable,
    )
    .expect("copy PE fixture");
    let system = system(root.path());
    let direct = Command::new(&executable)
        .arg("-l")
        .env_clear()
        .envs(&system.environment)
        .current_dir(root.path())
        .stdin(Stdio::null())
        .output()
        .expect("direct Windows child");
    assert!(!direct.status.success());
    let error = system
        .read()
        .expect_err("child rejects unsupported argument");
    assert_eq!(error.status, Some(direct.status));
    assert!(error.source.is_none());
    let mut expected = format!(
        "reading system crontab (crontab -l): exit status {}: ",
        direct.status.code().expect("exit code") as u32
    )
    .into_bytes();
    expected.extend(direct.stderr);
    assert_eq!(error.bytes, expected);
    // A single '-' is a test-name filter and runs no tests; stdout is discarded.
    system
        .write(b"exact stdin bytes\0\xff")
        .expect("successful native install process");
}

#[test]
fn spawn_failure_keeps_the_windows_error_source() {
    let root = tempfile::tempdir().expect("fixture");
    let executable = root.path().join("crontab.exe");
    fs::write(&executable, b"not a PE executable").expect("invalid executable fixture");
    let system = system(root.path());
    let direct = direct_spawn_error(&executable, &system);
    let error = system
        .read()
        .expect_err("CreateProcess rejects invalid executable");
    assert_spawn_source(&error, &direct);
    assert!(
        error
            .bytes
            .starts_with(b"reading system crontab (crontab -l): fork/exec ")
    );
    assert!(error.bytes.ends_with(b": "));
}

#[test]
fn case_insensitive_lookup_and_explicit_same_file_override_implicit_dot() {
    let root = tempfile::tempdir().expect("fixture");
    let other = tempfile::tempdir().expect("other fixture");
    fs::write(root.path().join("crontab.custom"), b"invalid executable").expect("candidate");
    let mut system = system(root.path());
    system.environment.remove(&OsString::from("PATH"));
    system
        .environment
        .remove(&OsString::from("NoDefaultCurrentDirectoryInExePath"));
    system
        .environment
        .insert("pAtH".into(), other.path().as_os_str().into());
    system.environment.insert("pAtHeXt".into(), "CUSTOM".into());
    let dot = system
        .read()
        .expect_err("implicit current directory is refused");
    assert_eq!(dot.bytes, b"reading system crontab (crontab -l): exec: \"crontab\": cannot run executable found relative to current directory: ");
    fs::hard_link(
        root.path().join("crontab.custom"),
        other.path().join("crontab.custom"),
    )
    .expect("hard link identity");
    let direct = direct_spawn_error(&other.path().join("crontab.custom"), &system);
    let explicit = system
        .read()
        .expect_err("same-file explicit PATH candidate reaches CreateProcess");
    assert_spawn_source(&explicit, &direct);
    system
        .environment
        .insert("GODEBUG".into(), "execerrdot=1,execerrdot=0".into());
    system.environment.insert("pAtH".into(), OsString::new());
    let direct = direct_spawn_error(&root.path().join("crontab.custom"), &system);
    let permitted = system
        .read()
        .expect_err("explicit opt-in reaches CreateProcess");
    assert_spawn_source(&permitted, &direct);
}
