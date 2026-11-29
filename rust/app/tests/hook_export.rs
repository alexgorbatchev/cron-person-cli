use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const CRON: &str = "* * * * * echo hook-fixture\n";

struct Fixture {
    _root: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    store: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::tempdir()?;
        let home = root.path().join("home");
        let project = home.join("project");
        let store = root.path().join("state/cron-person/allowed.json");
        fs::create_dir_all(&project)?;
        fs::create_dir_all(store.parent().unwrap())?;
        // The hook discovers its directory from the process cwd. On macOS the
        // temporary root can use /var while getcwd returns /private/var.
        #[cfg(unix)]
        let (home, project) = (home.canonicalize()?, project.canonicalize()?);
        // Bound the discovery walk inside the fixture even when the leaf has no file.
        fs::write(home.join(".cronrc"), "# fixture root\n")?;
        fs::write(project.join(".cronrc"), CRON)?;
        let log = root.path().join("fallback.log");
        Ok(Self {
            _root: root,
            home,
            project,
            store,
            log,
        })
    }

    fn command(&self, binary: &Path, args: &[&OsStr], agent: &str) -> Command {
        let mut command = Command::new(binary);
        command
            .args(args)
            .current_dir(&self.project)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env(
                "XDG_STATE_HOME",
                self.store.parent().unwrap().parent().unwrap(),
            )
            .env("AGENT", agent)
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.log)
            .env_remove("RUST_ANYTHING_UNIT_HOOK")
            .env_remove("RUST_ANYTHING_UNIT_HOOK_EXPORT")
            .stdin(Stdio::null());
        command
    }

    fn compare(&self, args: &[&OsStr], agent: &str, native: bool) -> io::Result<Output> {
        if self.log.exists() {
            fs::remove_file(&self.log)?;
        }
        let original =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
        let expected = self.command(&original, args, agent).output()?;
        let actual = self
            .command(Path::new(env!("CARGO_BIN_EXE_cron-person")), args, agent)
            .output()?;
        assert_eq!(actual.status, expected.status, "{args:?}");
        assert_eq!(actual.stdout, expected.stdout, "{args:?}");
        assert_eq!(actual.stderr, expected.stderr, "{args:?}");
        assert_eq!(fs::read(&self.log)?.is_empty(), native, "{args:?}");
        Ok(actual)
    }
}

fn args<'a>(values: &[&'a str]) -> Vec<&'a OsStr> {
    values.iter().map(|value| OsStr::new(*value)).collect()
}

#[test]
fn real_hook_states_and_argument_forms_are_native() -> io::Result<()> {
    let f = Fixture::new()?;
    for agent in ["0", "1", " TRUE ", " YES ", "no"] {
        for values in [
            vec!["hook", "export"],
            vec!["hook", "export", "bash"],
            vec!["hook", "export", "ignored-shell"],
            vec!["hook", "export", "--", "--ignored-shell"],
            vec!["--config", "invalid-unused.json", "hook", "export"],
            vec!["hook", "export", "bash", "--config=invalid-unused.json"],
            vec!["hook", "--store", "missing.json", "export", "--store="],
        ] {
            let result = f.compare(&args(&values), agent, true)?;
            assert!(result.status.success());
            assert!(!result.stderr.is_empty());
        }
    }
    let store = store_rs::store::Store::new(&f.store).map_err(io::Error::other)?;
    store.allow(&f.project).map_err(io::Error::other)?;
    let authorized = fs::read(&f.store)?;
    let output = f.compare(&args(&["hook", "export"]), "0", true)?;
    assert!(output.stderr.is_empty(), "{output:?}");
    fs::write(f.project.join(".cronrc"), format!("{CRON}# changed\n"))?;
    assert!(
        f.compare(&args(&["hook", "export"]), "1", true)?
            .stderr
            .starts_with(b"WARN: modified")
    );
    assert_eq!(fs::read(&f.store)?, authorized);
    fs::remove_file(f.project.join(".cronrc"))?;
    assert!(
        f.compare(&args(&["hook", "export"]), "1", true)?
            .stderr
            .starts_with(b"WARN: unauthorized")
    );
    for values in [
        vec!["hook", "export", "--help"],
        vec!["hook", "export", "bash", "extra"],
        vec!["hook", "export", "--unknown"],
    ] {
        f.compare(&args(&values), "1", true)?;
    }
    Ok(())
}

#[test]
fn explicit_store_flags_and_read_errors_preserve_diagnostics() -> io::Result<()> {
    let f = Fixture::new()?;
    let other = f.home.join("alternate.json");
    fs::create_dir(&other)?;
    let values = [
        OsStr::new("--store"),
        other.as_os_str(),
        OsStr::new("hook"),
        OsStr::new("export"),
    ];
    for agent in ["0", "1"] {
        let result = f.compare(&values, agent, true)?;
        assert!(!result.status.success());
        let displayed = if cfg!(windows) {
            b"~\\alternate.json".as_slice()
        } else {
            b"~/alternate.json".as_slice()
        };
        assert!(
            result
                .stderr
                .windows(displayed.len())
                .any(|value| value == displayed),
            "{result:?}"
        );
        let result = f.compare(
            &args(&[
                "hook",
                "export",
                "--store",
                "../../state/cron-person/allowed.json",
            ]),
            agent,
            true,
        )?;
        assert!(result.status.success());
    }
    Ok(())
}

#[test]
fn missing_home_reports_default_store_failure() -> io::Result<()> {
    let f = Fixture::new()?;
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
    let mut outputs = Vec::new();
    for binary in [
        original.as_path(),
        Path::new(env!("CARGO_BIN_EXE_cron-person")),
    ] {
        outputs.push(
            f.command(binary, &args(&["hook", "export"]), "1")
                .env_remove("HOME")
                .env_remove("USERPROFILE")
                .env_remove("XDG_STATE_HOME")
                .output()?,
        );
    }
    assert_eq!(outputs[0].status, outputs[1].status);
    assert_eq!(outputs[0].stdout, outputs[1].stdout);
    assert_eq!(outputs[0].stderr, outputs[1].stderr);
    assert!(outputs[1].stderr.starts_with(b"ERR: resolving store path:"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn raw_store_filename_bytes_reach_the_process_diagnostic() -> io::Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let f = Fixture::new()?;
    for name in [
        OsString::from("store-ñ\n.json"),
        OsString::from_vec(b"store-\xff\n.json".to_vec()),
    ] {
        let invalid_name = name.to_str().is_none();
        let store = f.home.join(name);
        match fs::create_dir(&store) {
            Ok(()) => {}
            Err(error) if invalid_name && error.raw_os_error() == Some(libc::EILSEQ) => {
                eprintln!("host rejected raw store filename fixture: {error}");
                continue;
            }
            Err(error) => return Err(error),
        }
        let result = f.compare(
            &[
                OsStr::new("hook"),
                OsStr::new("export"),
                OsStr::new("--store"),
                store.as_os_str(),
            ],
            "1",
            true,
        )?;
        assert!(!result.status.success());
        if invalid_name {
            assert!(result.stderr.contains(&0xff));
        }
        assert!(
            !result
                .stderr
                .windows(3)
                .any(|bytes| bytes == [0xef, 0xbf, 0xbd])
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn removed_cwd_preserves_store_and_discovery_error_order() -> io::Result<()> {
    let f = Fixture::new()?;
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
    let leaf = f.project.join("removed-cwd");
    let bad_store = f.home.join("store-is-directory");
    fs::create_dir(&bad_store)?;
    for store in [
        None,
        Some(OsStr::new("relative.json")),
        Some(bad_store.as_os_str()),
    ] {
        let mut outputs = Vec::new();
        for binary in [
            original.as_path(),
            Path::new(env!("CARGO_BIN_EXE_cron-person")),
        ] {
            fs::create_dir(&leaf)?;
            let mut values = vec![
                OsStr::new("-c"),
                OsStr::new("rmdir \"$1\"; shift; exec \"$@\""),
                OsStr::new("hook-cwd-fixture"),
                leaf.as_os_str(),
                binary.as_os_str(),
                OsStr::new("hook"),
                OsStr::new("export"),
            ];
            if let Some(path) = store {
                values.extend([OsStr::new("--store"), path]);
            }
            outputs.push(
                f.command(Path::new("/bin/sh"), &values, "1")
                    .current_dir(&leaf)
                    .output()?,
            );
            assert!(!leaf.exists());
        }
        assert_eq!(outputs[0].status, outputs[1].status);
        assert_eq!(outputs[0].stdout, outputs[1].stdout);
        assert_eq!(outputs[0].stderr, outputs[1].stderr);
        assert!(!outputs[1].status.success());
    }
    Ok(())
}

#[test]
fn hook_export_kill_switch_preserves_original() -> io::Result<()> {
    let f = Fixture::new()?;
    for key in ["RUST_ANYTHING_UNIT_HOOK", "RUST_ANYTHING_UNIT_HOOK_EXPORT"] {
        fs::write(&f.log, "")?;
        let original =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
        let expected = f
            .command(&original, &args(&["hook", "export"]), "0")
            .output()?;
        let actual = f
            .command(
                Path::new(env!("CARGO_BIN_EXE_cron-person")),
                &args(&["hook", "export"]),
                "0",
            )
            .env(key, "original")
            .output()?;
        assert_eq!(actual.status, expected.status);
        assert_eq!(actual.stdout, expected.stdout);
        assert_eq!(actual.stderr, expected.stderr);
        assert!(!fs::read(&f.log)?.is_empty());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn warning_write_failure_preserves_exit_and_signal() -> io::Result<()> {
    use std::os::{
        fd::OwnedFd,
        unix::{net::UnixStream, process::ExitStatusExt},
    };
    let f = Fixture::new()?;
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
    for binary in [
        original.as_path(),
        Path::new(env!("CARGO_BIN_EXE_cron-person")),
    ] {
        let output = f
            .command(binary, &args(&["hook", "export"]), "0")
            .stderr(fs::File::options().write(true).open("/dev/full")?)
            .output()?;
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let (writer, reader) = UnixStream::pair()?;
        drop(reader);
        let fd: OwnedFd = writer.into();
        let output = f
            .command(binary, &args(&["hook", "export"]), "0")
            .stderr(Stdio::from(fd))
            .output()?;
        assert_eq!(output.status.signal(), Some(libc::SIGPIPE));
    }
    Ok(())
}
