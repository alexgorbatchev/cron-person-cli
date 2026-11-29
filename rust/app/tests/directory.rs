use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const CRON: &str = "NAME=value\n* * * * * echo directory\n@daily echo daily\n";

struct Fixture {
    root: tempfile::TempDir,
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
        fs::write(home.join(".cronrc"), "# discovery boundary\n")?;
        fs::write(project.join(".cronrc"), CRON)?;
        let log = root.path().join("fallback.log");
        Ok(Self {
            root,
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
            .env_remove("RUST_ANYTHING_UNIT_STORE")
            .stdin(Stdio::null());
        command
    }

    fn compare(&self, args: &[&OsStr], agent: &str, native: bool) -> io::Result<Output> {
        fs::write(&self.log, "")?;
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
fn directory_operations_preserve_outputs_and_authorization_effects() -> io::Result<()> {
    let f = Fixture::new()?;
    for agent in ["0", "1", " YES "] {
        for values in [
            vec!["dir", "check"],
            vec!["dir", "status", ""],
            vec!["allow", "."],
            vec!["dir", "allow"],
            vec!["dir", "status"],
            vec!["deny", "."],
            vec!["dir", "deny"],
        ] {
            assert!(f.compare(&args(&values), agent, true)?.status.success());
        }
    }
    let st = store_rs::store::Store::new(&f.store).map_err(io::Error::other)?;
    assert!(st.list().map_err(io::Error::other)?.is_empty());
    f.compare(&args(&["allow"]), "1", true)?;
    assert_eq!(st.list().map_err(io::Error::other)?.len(), 1);
    fs::write(f.project.join(".cronrc"), format!("{CRON}# changed\n"))?;
    for agent in ["0", "1"] {
        assert!(
            f.compare(&args(&["dir", "status"]), agent, true)?
                .stdout
                .windows(7)
                .any(|w| w == b"changed")
        );
    }
    fs::remove_file(f.project.join(".cronrc"))?;
    f.compare(&args(&["dir", "status", "."]), "0", true)?;
    f.compare(&args(&["dir", "check", "."]), "1", true)?;
    fs::write(f.project.join(".cronrc"), "# empty\n")?;
    f.compare(&args(&["dir", "check"]), "0", true)?;
    Ok(())
}

#[test]
fn syntax_failures_and_explicit_store_paths_preserve_error_order() -> io::Result<()> {
    let f = Fixture::new()?;
    fs::write(f.project.join(".cronrc"), "invalid schedule\n")?;
    for agent in ["0", "1"] {
        for values in [
            vec!["dir", "check"],
            vec!["dir", "status"],
            vec!["allow"],
            vec!["dir", "allow"],
        ] {
            assert!(!f.compare(&args(&values), agent, true)?.status.success());
        }
    }
    let bad = f.home.join("store-is-directory");
    fs::create_dir(&bad)?;
    for operation in ["allow", "deny", "status", "check"] {
        f.compare(
            &[
                OsStr::new("--store"),
                bad.as_os_str(),
                OsStr::new("dir"),
                OsStr::new(operation),
            ],
            "1",
            true,
        )?;
    }
    fs::write(f.project.join(".cronrc"), CRON)?;
    f.compare(&args(&["--store", "relative.json", "allow"]), "0", true)?;
    f.compare(&args(&["--store", "relative.json", "deny"]), "0", true)?;
    Ok(())
}

#[test]
fn discovery_flags_and_metadata_forms_keep_the_native_contract() -> io::Result<()> {
    let f = Fixture::new()?;
    let child = f.project.join("nested");
    fs::create_dir(&child)?;
    for operation in ["check", "status", "allow", "deny"] {
        let original =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
        let values = args(&["dir", operation]);
        let expected = f
            .command(&original, &values, "0")
            .current_dir(&child)
            .output()?;
        let actual = f
            .command(Path::new(env!("CARGO_BIN_EXE_cron-person")), &values, "0")
            .current_dir(&child)
            .output()?;
        assert_eq!(actual.status, expected.status);
        assert_eq!(actual.stdout, expected.stdout);
        assert_eq!(actual.stderr, expected.stderr);
    }
    for values in [
        vec!["dir"],
        vec!["dir", "unknown"],
        vec!["dir", "check", "--help"],
        vec!["allow", "a", "b"],
        vec!["deny", "--unknown"],
        vec!["dir", "status", ".", "--config=unused"],
    ] {
        f.compare(&args(&values), "0", true)?;
    }
    f.compare(&args(&["--config=unused", "dir", "check"]), "1", true)?;
    Ok(())
}

#[test]
fn dash_prefixed_paths_are_native_for_aliases_and_dir_commands() -> io::Result<()> {
    let f = Fixture::new()?;
    for name in ["-dir", "--store", "--config=literal", "-h", "--", "-"] {
        let target = f.project.join(name);
        fs::create_dir(&target)?;
        fs::write(target.join(".cronrc"), CRON)?;
        for agent in ["0", "1"] {
            for mut values in [
                vec!["dir", "check"],
                vec!["allow"],
                vec!["dir", "status"],
                vec!["deny"],
                vec!["dir", "allow"],
                vec!["dir", "status"],
                vec!["dir", "deny"],
            ] {
                values.extend(["--", name]);
                assert!(f.compare(&args(&values), agent, true)?.status.success());
            }
        }
    }
    // A lone dash is already positional in pflag without a delimiter.
    for values in [
        vec!["allow", "-"],
        vec!["dir", "check", "-"],
        vec!["deny", "-"],
    ] {
        assert!(f.compare(&args(&values), "1", true)?.status.success());
    }
    let st = store_rs::store::Store::new(&f.store).map_err(io::Error::other)?;
    assert!(st.list().map_err(io::Error::other)?.is_empty());
    Ok(())
}

#[test]
fn dash_prefixed_path_errors_and_global_flags_are_native() -> io::Result<()> {
    let f = Fixture::new()?;
    let target = f.project.join("-dir");
    fs::create_dir(&target)?;
    fs::write(target.join(".cronrc"), CRON)?;
    let invalid = f.project.join("-invalid");
    fs::create_dir(&invalid)?;
    fs::write(invalid.join(".cronrc"), "invalid schedule\n")?;
    for agent in ["0", "1"] {
        for name in ["-missing", "-invalid"] {
            for mut values in [vec!["allow"], vec!["dir", "allow"], vec!["dir", "check"]] {
                values.extend(["--", name]);
                assert!(!f.compare(&args(&values), agent, true)?.status.success());
            }
        }
        for values in [
            vec!["--store", "../dash-store.json", "allow", "--", "-dir"],
            vec!["dir", "--store=../dash-store.json", "deny", "--", "-dir"],
            vec!["dir", "check", "--config=unused.json", "--", "-dir"],
        ] {
            assert!(f.compare(&args(&values), agent, true)?.status.success());
        }
    }
    let bad_store = f.home.join("store-is-directory");
    fs::create_dir(&bad_store)?;
    for operation in ["allow", "deny", "status", "check"] {
        let output = f.compare(
            &[
                OsStr::new("dir"),
                OsStr::new(operation),
                OsStr::new("--store"),
                bad_store.as_os_str(),
                OsStr::new("--"),
                OsStr::new("-dir"),
            ],
            "1",
            true,
        )?;
        assert_eq!(output.status.success(), operation == "check");
    }
    Ok(())
}

#[test]
fn directory_kill_switch_runs_the_original() -> io::Result<()> {
    let f = Fixture::new()?;
    let target = f.project.join("-dir");
    fs::create_dir(&target)?;
    fs::write(target.join(".cronrc"), CRON)?;
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference");
    for values in [
        vec!["dir", "check"],
        vec!["dir", "check", "--", "-dir"],
        vec!["allow", "--", "-dir"],
        vec!["deny", "--", "-dir"],
    ] {
        fs::write(&f.log, "")?;
        let values = args(&values);
        let expected = f.command(&original, &values, "1").output()?;
        let actual = f
            .command(Path::new(env!("CARGO_BIN_EXE_cron-person")), &values, "1")
            .env("RUST_ANYTHING_UNIT_STORE", "original")
            .output()?;
        assert_eq!(actual.stdout, expected.stdout);
        assert_eq!(actual.stderr, expected.stderr);
        assert_eq!(actual.status, expected.status);
        assert!(!fs::read(&f.log)?.is_empty());
    }
    assert!(f.root.path().exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn non_utf8_paths_and_task_bytes_survive_native_output() -> io::Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let f = Fixture::new()?;
    for name in [
        OsString::from("raw-command"),
        OsString::from_vec(b"raw-\xff".to_vec()),
    ] {
        let invalid_name = name.to_str().is_none();
        let dir = f.home.join(name);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if invalid_name && error.raw_os_error() == Some(libc::EILSEQ) => {
                eprintln!("host rejected raw directory fixture: {error}");
                continue;
            }
            Err(error) => return Err(error),
        }
        fs::write(dir.join(".cronrc"), b"* * * * * echo \xfe\n")?;
        for operation in ["check", "status", "deny"] {
            let result = f.compare(
                &[OsStr::new("dir"), OsStr::new(operation), dir.as_os_str()],
                "0",
                true,
            )?;
            if invalid_name {
                assert!(result.stdout.contains(&0xff));
            }
        }
        if invalid_name {
            // Authorization serialization follows the approved Rust JSON contract.
            // Its rejection must still preserve the original path in the diagnostic.
            let result = f
                .command(
                    Path::new(env!("CARGO_BIN_EXE_cron-person")),
                    &[OsStr::new("allow"), dir.as_os_str()],
                    "1",
                )
                .output()?;
            assert!(!result.status.success());
            assert!(result.stderr.contains(&0xff), "{:?}", result.stderr);
            assert_eq!(result.stderr, b"ERR: allowing directory ~/raw-\xff: marshaling store data: path contains invalid UTF-8 characters\n");
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn stdout_failures_preserve_exit_and_sigpipe() -> io::Result<()> {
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
        let values = args(&["dir", "check"]);
        let result = f
            .command(binary, &values, "0")
            .stdout(fs::File::options().write(true).open("/dev/full")?)
            .output()?;
        assert_eq!(result.status.code(), Some(1));
        assert!(
            result
                .stderr
                .windows(23)
                .any(|s| s == b"no space left on device")
        );
        let (writer, reader) = UnixStream::pair()?;
        drop(reader);
        let fd: OwnedFd = writer.into();
        let result = f
            .command(binary, &values, "0")
            .stdout(Stdio::from(fd))
            .output()?;
        assert_eq!(result.status.signal(), Some(libc::SIGPIPE));
    }
    Ok(())
}
