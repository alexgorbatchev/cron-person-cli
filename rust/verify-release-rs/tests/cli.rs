use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One test at a time starts programs. A program started while another test writes its executable inherits the open
/// file, and running that executable then fails with "text file busy".
fn spawning() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn literal_one_argument_reaches_verification_and_wrong_count_prints_usage() {
    let _spawning = spawning();
    let fixture = tempfile::tempdir().unwrap();
    for arguments in [vec![], vec!["first", "second"], vec!["--", "tag"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_verify-release"))
            .args(arguments)
            .current_dir(fixture.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, b"usage: verify-release <tag>\n");
    }
    for argument in ["--", "--help", "--version", "-x", ""] {
        let output = Command::new(env!("CARGO_BIN_EXE_verify-release"))
            .arg(argument)
            .current_dir(fixture.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(
            output
                .stderr
                .starts_with(b"FAIL: reading .goreleaser.yml: open .goreleaser.yml:")
        );
    }
}

#[cfg(feature = "characterization")]
#[test]
fn real_child_version_capture_preserves_raw_bytes_trim_and_exit_errors() {
    let _spawning = spawning();
    use base64::Engine;
    use cron_person_verify_release::verifier;
    let fixture = tempfile::tempdir().unwrap();
    let executable = fixture.path().join(if cfg!(windows) {
        "version.exe"
    } else {
        "version"
    });
    std::fs::copy(
        env!("CARGO_BIN_EXE_verify-release-version-fixture"),
        &executable,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    for (bytes, status, expected) in [
        (b"\xc2\xa0 1.2.3\r\n\xe3\x80\x80".as_slice(), 0, Ok(())),
        (
            b"\xff\n".as_slice(),
            0,
            Err("--version printed \"\\xff\", want \"1.2.3\""),
        ),
        (
            b"1.2.3".as_slice(),
            7,
            Err("running --version: exit status 7"),
        ),
    ] {
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let reply = serde_json::json!({"stdout":encode(bytes), "stderr":encode(b"ignored stderr"), "status":status});
        std::fs::write(
            executable.with_extension("fixture"),
            serde_json::to_vec(&reply).unwrap(),
        )
        .unwrap();
        assert_eq!(
            verifier::check_running_version(&executable, "1.2.3"),
            expected.map_err(Into::into)
        );
    }
    std::fs::remove_file(&executable).unwrap();
}

#[cfg(unix)]
#[test]
fn raw_argv_is_an_argument_and_not_a_usage_error() {
    let _spawning = spawning();
    use std::os::unix::ffi::OsStringExt;
    let fixture = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_verify-release"))
        .arg(std::ffi::OsString::from_vec(b"v1.2.3-\xff".to_vec()))
        .current_dir(fixture.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        output
            .stderr
            .starts_with(b"FAIL: reading .goreleaser.yml: open .goreleaser.yml:")
    );
}
