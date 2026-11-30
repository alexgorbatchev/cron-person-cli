use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use store_rs::store::Store;

struct Fixture {
    _root: tempfile::TempDir,
    home: PathBuf,
    store: PathBuf,
    config: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::tempdir()?;
        let home = root.path().join("home");
        fs::create_dir(&home)?;
        fs::create_dir(root.path().join("state"))?;
        fs::write(home.join(".cronrc"), "# discovery boundary\n")?;
        Ok(Self {
            store: root.path().join("state/allowed.json"),
            config: root.path().join("config/cron-person/config.json"),
            log: root.path().join("fallback.log"),
            home,
            _root: root,
        })
    }

    fn command(&self, native: bool, args: &[&OsStr], agent: &str) -> Command {
        let original = std::env::var_os("HISTORY_GO_REFERENCE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference")
            });
        let mut command = Command::new(if native {
            Path::new(env!("CARGO_BIN_EXE_cron-person"))
        } else {
            &original
        });
        command
            .args([OsStr::new("--store"), self.store.as_os_str()])
            .args(args)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env(
                "XDG_CONFIG_HOME",
                self.config.parent().unwrap().parent().unwrap(),
            )
            .env("AGENT", agent)
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.log)
            .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
            .stdin(Stdio::null());
        command
    }

    fn compare(&self, args: &[&OsStr], agent: &str, native: bool) -> io::Result<Output> {
        fs::write(&self.log, "")?;
        let expected = self.command(false, args, agent).output()?;
        let actual = self.command(true, args, agent).output()?;
        assert_eq!(actual.status, expected.status, "{args:?}");
        assert_eq!(actual.stdout, expected.stdout, "{args:?}");
        assert_eq!(actual.stderr, expected.stderr, "{args:?}");
        assert_eq!(fs::read(&self.log)?.is_empty(), native, "{args:?}");
        Ok(actual)
    }

    fn approve(&self, name: &str, text: &[u8]) -> io::Result<PathBuf> {
        let dir = self.home.join(name);
        fs::create_dir(&dir)?;
        fs::write(dir.join(".cronrc"), text)?;
        Store::new(&self.store)
            .and_then(|st| st.allow(&dir))
            .map_err(io::Error::other)?;
        Ok(dir)
    }
}

fn args<'a>(values: &[&'a str]) -> Vec<&'a OsStr> {
    values.iter().map(|value| OsStr::new(*value)).collect()
}

#[test]
fn mixed_snapshots_are_sorted_and_skipped_reasons_remain_visible() -> io::Result<()> {
    let f = Fixture::new()?;
    f.approve("z-two", b"* * * * * echo z\n@daily echo day\n")?;
    f.approve("a-one", b"0 9 * * MON echo a\n")?;
    f.approve("c-empty", b"# empty\n")?;
    let changed = f.approve("b-changed", b"* * * * * echo old\n")?;
    fs::write(changed.join(".cronrc"), "* * * * * echo new\n")?;
    let missing = f.approve("d-missing", b"@daily echo missing\n")?;
    fs::remove_file(missing.join(".cronrc"))?;
    let orphan = f.approve("e-orphan", b"@daily echo orphan\n")?;
    fs::remove_dir_all(orphan)?;
    let invalid = f.approve("f-invalid", b"@daily echo valid\n")?;
    fs::write(invalid.join(".cronrc"), "invalid schedule\n")?;
    // A matching stored hash reaches parse failure rather than changed-file status.
    let mut records: serde_json::Value = serde_json::from_slice(&fs::read(&f.store)?)?;
    for record in records.as_array_mut().unwrap() {
        if record["dir"] == invalid.to_str().unwrap() {
            record["hash"] = store_rs::store::compute_hash(b"invalid schedule\n").into();
        }
    }
    fs::write(&f.store, serde_json::to_vec(&records)?)?;
    for agent in ["0", "1", " YES "] {
        for values in [vec!["status"], vec!["task", "list"]] {
            assert!(f.compare(&args(&values), agent, true)?.status.success());
        }
    }
    Ok(())
}

#[test]
fn configuration_states_and_error_precedence_match_the_original() -> io::Result<()> {
    let f = Fixture::new()?;
    fs::create_dir_all(f.config.parent().unwrap())?;
    for contents in [
        None,
        Some("{}"),
        Some("{\"history\":{\"max_run_mb\":0}}"),
        Some("{\"unknown\":true}"),
        Some("{\"history\":{\"max_size_mb\":-1}}"),
        Some("{"),
        Some("null"),
        Some("{} {}"),
        Some("{\"history\":false}"),
    ] {
        if let Some(text) = contents {
            fs::write(&f.config, text)?;
        }
        for agent in ["0", "1"] {
            assert!(f.compare(&args(&["status"]), agent, true)?.status.success());
            f.compare(
                &[
                    OsStr::new("--config"),
                    f.config.as_os_str(),
                    OsStr::new("status"),
                ],
                agent,
                true,
            )?;
        }
    }
    fs::remove_file(&f.config)?;
    fs::create_dir(&f.config)?;
    f.compare(&args(&["status"]), "1", true)?;
    // A bad store fails before even resolving an absent HOME for configuration.
    fs::write(&f.store, "bad json")?;
    let actual = f
        .command(true, &args(&["status"]), "1")
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env_remove("XDG_CONFIG_HOME")
        .output()?;
    assert!(!actual.status.success());
    assert!(actual.stderr.starts_with(b"ERR: loading store from "));
    fs::remove_file(&f.store)?;
    let expected = f
        .command(false, &args(&["status"]), "1")
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env_remove("XDG_CONFIG_HOME")
        .output()?;
    let actual = f
        .command(true, &args(&["status"]), "1")
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env_remove("XDG_CONFIG_HOME")
        .output()?;
    assert_eq!(actual.stderr, expected.stderr);
    assert_eq!(actual.status, expected.status);
    Ok(())
}

#[test]
fn empty_stores_metadata_errors_and_kill_switch_are_explicit() -> io::Result<()> {
    let f = Fixture::new()?;
    for agent in ["0", "1"] {
        f.compare(&args(&["status"]), agent, true)?;
        f.compare(&args(&["task", "list"]), agent, true)?;
        f.compare(&args(&["task", "history"]), agent, true)?;
        for values in [
            vec!["status", "--help"],
            vec!["status", "extra"],
            vec!["task", "list", "--unknown"],
            vec!["task", "list", "--limit", "3"],
            vec!["task"],
        ] {
            f.compare(&args(&values), agent, true)?;
        }
        for values in [vec!["status"], vec!["task", "list"]] {
            let expected = f.command(false, &args(&values), agent).output()?;
            fs::write(&f.log, "")?;
            let actual = f
                .command(true, &args(&values), agent)
                .env("RUST_ANYTHING_UNIT_INSPECTION", "original")
                .output()?;
            assert_eq!(actual.stdout, expected.stdout);
            assert_eq!(actual.stderr, expected.stderr);
            assert_eq!(actual.status, expected.status);
            assert!(!fs::read(&f.log)?.is_empty());
        }
    }
    Ok(())
}

#[test]
fn history_and_log_require_native_execution_on_every_host() -> io::Result<()> {
    let f = Fixture::new()?;
    for agent in ["0", "1"] {
        for values in [vec!["task", "history"], vec!["task", "log", "missing"]] {
            fs::write(&f.log, "")?;
            let expected = f.command(false, &args(&values), agent).output()?;
            let actual = f
                .command(true, &args(&values), agent)
                .env(
                    "CRON_PERSON_GO_REFERENCE",
                    f._root.path().join("absent-reference"),
                )
                .output()?;
            assert_eq!(actual.status, expected.status);
            assert_eq!(actual.stdout, expected.stdout);
            assert_eq!(actual.stderr, expected.stderr);
            assert!(
                fs::read(&f.log)?.is_empty(),
                "history/log must stay native on Windows too"
            );
        }
    }
    Ok(())
}

#[test]
fn inherited_month_question_mark_crash_returns_the_approved_description_error() -> io::Result<()> {
    let f = Fixture::new()?;
    let dir = f.approve("question", b"0 9 * ? * echo question\n")?;
    let original = f.command(false, &args(&["task", "list"]), "1").output()?;
    assert_eq!(original.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&original.stderr).contains("index out of range [-1]"));
    let actual = f.command(true, &args(&["task", "list"]), "1").output()?;
    assert_eq!(actual.status.code(), Some(1));
    assert!(actual.stdout.is_empty());
    let path = Path::new("~").join("question").join(".cronrc");
    assert_eq!(
        actual.stderr,
        format!(
            "ERR: describing schedule at {}:1: describing schedule: cannot describe month \"?\"\n",
            path.display()
        )
        .as_bytes()
    );
    assert!(dir.join(".cronrc").is_file());
    Ok(())
}

#[cfg(unix)]
#[test]
fn raw_bytes_and_single_line_warnings_survive_native_inspection() -> io::Result<()> {
    use std::os::unix::ffi::OsStringExt;
    let f = Fixture::new()?;
    f.approve("command", b"@daily printf '\xff'\n")?;
    let changed = f.home.join("line\r\n");
    fs::create_dir(&changed)?;
    fs::write(changed.join(".cronrc"), "# after\n")?;
    let mut records: serde_json::Value = serde_json::from_slice(&fs::read(&f.store)?)?;
    records.as_array_mut().unwrap().push(serde_json::json!({
        "dir": changed, "path": changed.join(".cronrc"),
        "hash": store_rs::store::compute_hash(b"# after\n"),
        "allowed_at": "2026-01-01T00:00:00Z"
    }));
    fs::write(&f.store, serde_json::to_vec(&records)?)?;
    let config = f
        ._root
        .path()
        .join(std::ffi::OsString::from_vec(b"raw-\xff.json".to_vec()));
    let config = match fs::write(&config, b"{") {
        Ok(()) => Some(config),
        Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
            eprintln!("host rejected raw configuration fixture: {error}");
            None
        }
        Err(error) => return Err(error),
    };
    for agent in ["0", "1"] {
        f.compare(&args(&["task", "list"]), agent, true)?;
        f.compare(&args(&["status"]), agent, true)?;
        if let Some(config) = &config {
            f.compare(
                &[
                    OsStr::new("--config"),
                    config.as_os_str(),
                    OsStr::new("status"),
                ],
                agent,
                true,
            )?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn failed_stdout_and_ignored_warning_write_errors_match_go() -> io::Result<()> {
    let f = Fixture::new()?;
    let dir = f.approve("missing", b"@daily echo gone\n")?;
    fs::remove_file(dir.join(".cronrc"))?;
    for values in [vec!["status"], vec!["task", "list"]] {
        for native in [false, true] {
            let actual = f
                .command(native, &args(&values), "0")
                .stdout(fs::OpenOptions::new().write(true).open("/dev/full")?)
                .output()?;
            assert_eq!(actual.status.code(), Some(1));
            assert!(
                String::from_utf8_lossy(&actual.stderr)
                    .contains("write /dev/stdout: no space left on device")
            );
        }
    }
    let actual = f
        .command(true, &args(&["task", "list"]), "1")
        .stderr(fs::OpenOptions::new().write(true).open("/dev/full")?)
        .output()?;
    assert!(actual.status.success());
    Ok(())
}
