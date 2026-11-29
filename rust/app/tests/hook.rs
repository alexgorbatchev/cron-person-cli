use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn original() -> PathBuf {
    std::env::var_os("CRON_PERSON_GO_REFERENCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join(if cfg!(windows) {
                "../../bin/cron-person-go-reference.exe"
            } else {
                "../../bin/cron-person-go-reference"
            })
        })
}

fn command<A: AsRef<OsStr>>(executable: &Path, args: &[A], agent: &str, log: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .args(args)
        .env("AGENT", agent)
        .env("RUST_ANYTHING_FALLBACK_LOG", log)
        .env_remove("RUST_ANYTHING_UNIT_HOOK")
        .env_remove("RUST_ANYTHING_UNIT_HOOK_EXPORT")
        .stdin(Stdio::null());
    command
}

fn same_output(expected: &Output, actual: &Output) {
    assert_eq!(actual.status, expected.status);
    assert_eq!(actual.stdout, expected.stdout);
    assert_eq!(actual.stderr, expected.stderr);
}

#[test]
fn scripts_and_metadata_are_native_and_hook_switch_preserves_original() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let rust = Path::new(env!("CARGO_BIN_EXE_cron-person"));
    for args in [
        vec!["hook", "bash"],
        vec!["hook", "zsh"],
        vec!["hook", "fish"],
        vec!["hook", "--", "bash"],
        vec!["--store", "unused.json", "hook", "bash"],
        vec!["hook", "bash", "--config", "unused.json"],
        vec![
            "hook",
            "--store",
            "first.json",
            "bash",
            "--store",
            "last.json",
        ],
        vec!["hook", "bash", "--store", "--path-looking-like-a-flag"],
    ] {
        let log = fixture.path().join("fallback.log");
        let expected = command(&original(), &args, "0", &log).output()?;
        let actual = command(rust, &args, "0", &log).output()?;
        same_output(&expected, &actual);
        assert!(
            fs::read(&log)?.is_empty(),
            "native generation fell back: {args:?}"
        );
        fs::remove_file(log)?;
    }
    for (args, native) in [
        (vec!["hook", "--help"], true),
        (vec!["hook", "unknown"], true),
        (vec!["hook"], true),
        (vec!["hook", "bash", "extra"], true),
    ] {
        let log = fixture.path().join("fallback.log");
        let expected = command(&original(), &args, "1", &log).output()?;
        let actual = command(rust, &args, "1", &log).output()?;
        same_output(&expected, &actual);
        assert_eq!(
            fs::read(&log)?.is_empty(),
            native,
            "fallback selection: {args:?}"
        );
        fs::remove_file(log)?;
    }
    for args in [
        vec!["hook", "bash"],
        vec!["hook", "unknown"],
        vec!["hook", ""],
        vec!["hook", "--", "--help"],
    ] {
        let log = fixture.path().join("fallback.log");
        let expected = command(&original(), &args, "0", &log).output()?;
        let actual = command(rust, &args, "0", &log)
            .env("RUST_ANYTHING_UNIT_HOOK", "original")
            .output()?;
        same_output(&expected, &actual);
        assert!(!fs::read(&log)?.is_empty(), "kill switch did not fall back");
        fs::remove_file(log)?;
    }
    Ok(())
}

fn unsupported_shells_are_native(shells: &[OsString]) -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    for agent in ["0", "1"] {
        for shell in shells {
            let args = [OsString::from("hook"), OsString::from("--"), shell.clone()];
            let log = fixture.path().join("fallback.log");
            let expected = command(&original(), &args, agent, &log).output()?;
            assert!(!expected.status.success(), "accepted shell {shell:?}");
            assert!(expected.stdout.is_empty());
            assert!(
                expected
                    .stderr
                    .windows(b"unsupported shell ".len())
                    .any(|part| part == b"unsupported shell "),
                "wrong Go command selected for {shell:?}: {:?}",
                expected.stderr
            );
            let actual = command(
                Path::new(env!("CARGO_BIN_EXE_cron-person")),
                &args,
                agent,
                &log,
            )
            .output()?;
            same_output(&expected, &actual);
            assert!(
                fs::read(&log)?.is_empty(),
                "unsupported shell fell back: {shell:?}"
            );
            fs::remove_file(log)?;
        }
    }
    Ok(())
}

#[test]
fn unsupported_quoted_empty_and_literal_flag_shells_are_native() -> io::Result<()> {
    unsupported_shells_are_native(
        &[
            "unknown",
            "BASH",
            "",
            "\"bash\"",
            "'bash'",
            "bash shell",
            "bash\nfish",
            "\\",
            "雪\u{a0}\u{f0000}",
            "--help",
            "-h",
            "--version",
            "--store",
            "--",
            "exported",
        ]
        .map(OsString::from),
    )
}

#[cfg(unix)]
#[test]
fn unsupported_raw_shell_bytes_are_native() -> io::Result<()> {
    use std::os::unix::ffi::OsStringExt;
    unsupported_shells_are_native(
        &[
            b"bad\xff".to_vec(),
            b"\xed\xa0\x80".to_vec(),
            b"\xc0\xaf".to_vec(),
            b"bash\xfe\"".to_vec(),
            b"-\xff".to_vec(),
            (1..=u8::MAX).collect(),
        ]
        .map(OsString::from_vec),
    )
}

#[cfg(windows)]
#[test]
fn unsupported_utf16_shells_preserve_go_wtf8() -> io::Result<()> {
    use std::os::windows::ffi::OsStringExt;
    unsupported_shells_are_native(&[
        OsString::from_wide(&[0xd800]),
        OsString::from_wide(&[0xdc00]),
        OsString::from_wide(&[0xd800, 0x0022, 0x005c]),
        OsString::from_wide(&[0x005c, 0xdc00, 0x0022]),
        OsString::from_wide(&[0xd800, 0xd800]),
        OsString::from_wide(&[0xd83d, 0xde80, 0xd800]),
    ])
}

#[cfg(target_os = "linux")]
#[test]
fn native_write_errors_preserve_go_diagnostics() -> io::Result<()> {
    let fixture = tempfile::tempdir()?;
    for agent in ["", "0", "1", "true", "yes", " TRUE ", " YES ", "no"] {
        let log = fixture.path().join("fallback.log");
        let expected = command(&original(), &["hook", "bash"], agent, &log)
            .stdout(fs::File::options().write(true).open("/dev/full")?)
            .output()?;
        let actual = command(
            Path::new(env!("CARGO_BIN_EXE_cron-person")),
            &["hook", "bash"],
            agent,
            &log,
        )
        .stdout(fs::File::options().write(true).open("/dev/full")?)
        .output()?;
        same_output(&expected, &actual);
        assert!(!actual.status.success());
        assert!(fs::read(&log)?.is_empty(), "write error fell back");
        fs::remove_file(log)?;
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn native_broken_stdout_preserves_sigpipe() -> io::Result<()> {
    use std::os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::ExitStatusExt},
    };
    let fixture = tempfile::tempdir()?;
    for executable in [
        original(),
        Path::new(env!("CARGO_BIN_EXE_cron-person")).to_path_buf(),
    ] {
        let (writer, reader) = UnixStream::pair()?;
        drop(reader);
        let fd: OwnedFd = writer.into();
        let output = command(
            &executable,
            &["hook", "bash"],
            "0",
            &fixture.path().join("fallback.log"),
        )
        .stdout(Stdio::from(fd))
        .output()?;
        assert_eq!(output.status.signal(), Some(libc::SIGPIPE));
        assert!(output.stderr.is_empty());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn native_broken_error_stream_preserves_sigpipe() -> io::Result<()> {
    use std::os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::ExitStatusExt},
    };
    let fixture = tempfile::tempdir()?;
    for executable in [
        original(),
        Path::new(env!("CARGO_BIN_EXE_cron-person")).to_path_buf(),
    ] {
        let (writer, reader) = UnixStream::pair()?;
        drop(reader);
        let fd: OwnedFd = writer.into();
        let output = command(
            &executable,
            &["hook", "bash"],
            "0",
            &fixture.path().join("fallback.log"),
        )
        .stdout(fs::File::options().write(true).open("/dev/full")?)
        .stderr(Stdio::from(fd))
        .output()?;
        assert_eq!(output.status.signal(), Some(libc::SIGPIPE));
        assert!(output.stdout.is_empty());
    }
    Ok(())
}
