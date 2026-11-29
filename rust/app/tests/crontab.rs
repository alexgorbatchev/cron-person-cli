#![cfg(unix)]

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::PermissionsExt,
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use store_rs::store::Store;

struct Fixture {
    root: tempfile::TempDir,
    home: PathBuf,
    store: PathBuf,
    config: PathBuf,
    backing: PathBuf,
    log: PathBuf,
    tools: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::tempdir()?;
        let home = root.path().join("home");
        let tools = root.path().join("tools");
        fs::create_dir(&home)?;
        fs::create_dir(&tools)?;
        fs::write(home.join(".cronrc"), "# discovery boundary\n")?;
        let script = tools.join("crontab");
        fs::write(&script, b"#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$CALLS\"\nif [ \"$FAULT\" = signal ]; then kill -TERM $$; fi\nif [ \"$1\" = -l ]; then\n  if [ \"$FAULT\" = read ]; then printf 'read failed' >&2; exit 7; fi\n  cat \"$BACKING\"\nelse\n  if [ \"$FAULT\" = write ]; then printf 'install failed' >&2; exit 9; fi\n  cat > \"$BACKING\"\nfi\n")?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            home,
            tools,
            store: root.path().join("state/allowed.json"),
            config: root.path().join("configuration/config.json"),
            backing: root.path().join("crontab"),
            log: root.path().join("fallback.log"),
            root,
        })
    }

    fn binary(native: bool) -> PathBuf {
        if native {
            env!("CARGO_BIN_EXE_cron-person").into()
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference")
        }
    }

    fn command(&self, native: bool, args: &[&OsStr], agent: &str) -> Command {
        // Darwin preserves the launched spelling in os.Executable. Use the same
        // physical identity that the generated-command comparison substitutes.
        let executable = Self::binary(native)
            .canonicalize()
            .expect("canonical fixture executable");
        let mut command = Command::new(executable);
        command
            .args([
                OsStr::new("--store"),
                self.store.as_os_str(),
                OsStr::new("--config"),
                self.config.as_os_str(),
            ])
            .args(args)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("AGENT", agent)
            .env("PATH", format!("{}:/usr/bin:/bin", self.tools.display()))
            .env("BACKING", &self.backing)
            .env("CALLS", self.root.path().join("calls"))
            .env_remove("FAULT")
            .env_remove("RUST_ANYTHING_UNIT_CRONTAB")
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.log)
            .stdin(Stdio::null());
        command
    }

    fn approve(&self, name: &OsStr, text: &[u8]) -> io::Result<PathBuf> {
        let dir = self.home.join(name);
        fs::create_dir(&dir)?;
        fs::write(dir.join(".cronrc"), text)?;
        Store::new(&self.store)
            .and_then(|store| store.allow(&dir))
            .map_err(io::Error::other)?;
        Ok(dir)
    }

    fn reset(&self, initial: &[u8]) -> io::Result<()> {
        fs::write(&self.backing, initial)?;
        fs::write(self.root.path().join("calls"), "")?;
        fs::write(&self.log, "")
    }

    fn normalize(bytes: &[u8], native: bool) -> Vec<u8> {
        let executable = Self::binary(native).canonicalize().unwrap();
        let needle = executable.as_os_str().as_bytes();
        let mut result = Vec::new();
        let mut rest = bytes;
        while let Some(at) = rest.windows(needle.len()).position(|part| part == needle) {
            result.extend_from_slice(&rest[..at]);
            result.extend_from_slice(b"[EXE]");
            rest = &rest[at + needle.len()..];
        }
        result.extend_from_slice(rest);
        result
    }

    fn compare(
        &self,
        args: &[&OsStr],
        agent: &str,
        initial: &[u8],
        fault: &str,
        native: bool,
    ) -> io::Result<Output> {
        self.reset(initial)?;
        let expected = self
            .command(false, args, agent)
            .env("FAULT", fault)
            .output()?;
        let expected_file = fs::read(&self.backing)?;
        let expected_calls = fs::read(self.root.path().join("calls"))?;
        self.reset(initial)?;
        let actual = self
            .command(true, args, agent)
            .env("FAULT", fault)
            .output()?;
        assert_eq!(actual.status, expected.status, "{args:?}");
        assert_eq!(
            Self::normalize(&actual.stdout, true),
            Self::normalize(&expected.stdout, false),
            "{args:?}"
        );
        assert_eq!(actual.stderr, expected.stderr, "{args:?}");
        assert_eq!(
            Self::normalize(&fs::read(&self.backing)?, true),
            Self::normalize(&expected_file, false),
            "installed content"
        );
        assert_eq!(fs::read(self.root.path().join("calls"))?, expected_calls);
        assert_eq!(
            fs::read(&self.log)?.is_empty(),
            native,
            "fallback selection"
        );
        Ok(actual)
    }
}

fn args<'a>(values: &[&'a str]) -> Vec<&'a OsStr> {
    values.iter().map(|value| OsStr::new(*value)).collect()
}

const EXISTING: &[u8] = b"# personal\n0 0 * * * echo existing\n";

#[test]
fn preview_install_and_uninstall_preserve_actual_commands_and_personal_entries() -> io::Result<()> {
    let f = Fixture::new()?;
    f.approve(
        OsStr::new("project 'quotes%"),
        b"* * * * * printf '%s\\n' 'a%b\\c'\n@daily echo daily\n",
    )?;
    f.approve(OsStr::new("empty"), b"# empty\n")?;
    for agent in ["0", "1", " YES "] {
        let shown = f.compare(&args(&["crontab", "show"]), agent, EXISTING, "", true)?;
        assert!(shown.status.success());
        assert!(
            shown
                .stdout
                .windows(
                    Fixture::binary(true)
                        .canonicalize()?
                        .as_os_str()
                        .as_bytes()
                        .len()
                )
                .any(|part| part
                    == Fixture::binary(true)
                        .canonicalize()
                        .unwrap()
                        .as_os_str()
                        .as_bytes())
        );
        assert!(fs::read(f.root.path().join("calls"))?.is_empty());
        let installed = f.compare(&args(&["crontab", "sync"]), agent, EXISTING, "", true)?;
        assert!(installed.status.success());
        let current = fs::read(&f.backing)?;
        assert!(current.starts_with(EXISTING));
        assert_eq!(fs::read(f.root.path().join("calls"))?, b"-l\n-\n");
        // The directory count includes approved snapshots with no tasks.
        if agent == "1" {
            assert!(installed.stdout.starts_with(b"synced_directories: 2\n"));
        }
        assert!(
            f.compare(&args(&["crontab", "uninstall"]), agent, &current, "", true)?
                .status
                .success()
        );
        assert_eq!(fs::read(&f.backing)?, [EXISTING, b"\n"].concat());
    }
    Ok(())
}

#[test]
fn configuration_is_checked_only_before_sync_and_uninstall_ignores_store_corruption()
-> io::Result<()> {
    let f = Fixture::new()?;
    f.approve(OsStr::new("project"), b"@daily echo day\n")?;
    fs::create_dir_all(f.config.parent().unwrap())?;
    for text in [
        "{\"unknown\":true}",
        "{",
        "{} {}",
        "{\"history\":{\"max_run_mb\":-1}}",
    ] {
        fs::write(&f.config, text)?;
        assert!(
            f.compare(&args(&["crontab", "show"]), "1", EXISTING, "", true)?
                .status
                .success()
        );
        let result = f.compare(&args(&["crontab", "sync"]), "1", EXISTING, "", true)?;
        assert!(!result.status.success());
        assert!(fs::read(f.root.path().join("calls"))?.is_empty());
    }
    fs::write(&f.store, "{")?;
    for agent in ["0", "1"] {
        assert!(
            f.compare(&args(&["crontab", "uninstall"]), agent, EXISTING, "", true)?
                .status
                .success()
        );
    }
    Ok(())
}

#[test]
fn changed_and_missing_directories_emit_exact_single_line_warnings() -> io::Result<()> {
    let f = Fixture::new()?;
    let original = f.approve(OsStr::new("project"), b"@daily echo old\n")?;
    let dir = f.home.join("raw-\nline");
    fs::rename(&original, &dir)?;
    // A malformed stored record can contain paths rejected by `allow`.
    let mut records: serde_json::Value = serde_json::from_slice(&fs::read(&f.store)?)?;
    records[0]["dir"] = serde_json::json!(dir);
    records[0]["path"] = serde_json::json!(dir.join(".cronrc"));
    fs::write(&f.store, serde_json::to_vec(&records)?)?;
    fs::write(dir.join(".cronrc"), "@daily echo changed\n")?;
    let missing = f.approve(OsStr::new("missing"), b"@daily echo gone\n")?;
    fs::remove_file(missing.join(".cronrc"))?;
    for agent in ["0", "1"] {
        for command in ["show", "sync"] {
            let result = f.compare(&args(&["crontab", command]), agent, EXISTING, "", true)?;
            assert_eq!(
                result.stderr.iter().filter(|byte| **byte == b'\n').count(),
                2
            );
            assert!(result.stderr.windows(2).any(|part| part == b"\\n"));
        }
    }
    Ok(())
}

#[test]
fn subprocess_failures_and_malformed_blocks_preserve_error_order_and_side_effects() -> io::Result<()>
{
    let f = Fixture::new()?;
    for agent in ["0", "1"] {
        for command in ["sync", "uninstall"] {
            for fault in ["read", "write", "signal"] {
                assert!(
                    !f.compare(&args(&["crontab", command]), agent, EXISTING, fault, true)?
                        .status
                        .success()
                );
            }
            assert!(
                !f.compare(
                    &args(&["crontab", command]),
                    agent,
                    b"# >>> cron-person managed block (DO NOT EDIT DIRECTLY) >>>\n",
                    "",
                    true
                )?
                .status
                .success()
            );
        }
    }
    Ok(())
}

#[test]
fn raw_configuration_paths_and_lock_failures_preserve_diagnostics() -> io::Result<()> {
    let mut f = Fixture::new()?;
    f.approve(OsStr::new("project"), b"@daily echo day\n")?;
    let config = f
        .root
        .path()
        .join(std::ffi::OsString::from_vec(b"config-\xff.json".to_vec()));
    match fs::create_dir(&config) {
        Ok(()) => {
            f.config = config;
            let failed = f.compare(&args(&["crontab", "sync"]), "1", EXISTING, "", true)?;
            assert!(failed.stderr.contains(&0xff));
            assert!(fs::read(f.root.path().join("calls"))?.is_empty());
            fs::remove_dir(&f.config)?;
        }
        Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
            eprintln!("host rejected raw configuration fixture: {error}");
        }
        Err(error) => return Err(error),
    }
    fs::create_dir(f.store.parent().unwrap().join("crontab.lock"))?;
    for command in ["sync", "uninstall"] {
        let failed = f.compare(&args(&["crontab", command]), "1", EXISTING, "", true)?;
        assert!(!failed.status.success());
        assert!(fs::read(f.root.path().join("calls"))?.is_empty());
    }
    Ok(())
}

#[test]
fn store_load_and_generated_path_errors_precede_system_updates() -> io::Result<()> {
    let mut f = Fixture::new()?;
    fs::create_dir_all(&f.store)?;
    for command in ["show", "sync"] {
        assert!(
            !f.compare(&args(&["crontab", command]), "1", EXISTING, "", true)?
                .status
                .success()
        );
        assert!(fs::read(f.root.path().join("calls"))?.is_empty());
    }
    fs::remove_dir(&f.store)?;
    f.approve(OsStr::new("project"), b"@daily echo day\n")?;
    f.config = f.root.path().join("line\nbreak.json");
    for command in ["show", "sync"] {
        assert!(
            !f.compare(&args(&["crontab", command]), "1", EXISTING, "", true)?
                .status
                .success()
        );
        assert!(fs::read(f.root.path().join("calls"))?.is_empty());
    }
    Ok(())
}

#[test]
fn absolute_paths_allow_uninstall_after_working_directory_is_removed() -> io::Result<()> {
    let f = Fixture::new()?;
    let deleted = f.home.join("removed");
    let mut outputs = Vec::new();
    for native in [false, true] {
        fs::create_dir(&deleted)?;
        f.reset(EXISTING)?;
        let base = f.command(native, &args(&["crontab", "uninstall"]), "1");
        // Remove cwd inside an isolated shell before exec; the test process never changes cwd.
        let result = Command::new("/bin/sh")
            .args([
                "-c",
                "cd \"$DELETED\" && rmdir \"$DELETED\" && exec \"$@\"",
                "launcher",
            ])
            .arg(base.get_program())
            .args(base.get_args())
            .envs(
                base.get_envs()
                    .filter_map(|(key, value)| value.map(|value| (key, value))),
            )
            .env("DELETED", &deleted)
            .current_dir(&f.home)
            .stdin(Stdio::null())
            .output()?;
        assert!(result.status.success(), "{result:?}");
        assert_eq!(fs::read(f.root.path().join("calls"))?, b"-l\n-\n");
        outputs.push(result);
    }
    assert_eq!(outputs[0].stdout, outputs[1].stdout);
    assert_eq!(outputs[0].stderr, outputs[1].stderr);
    Ok(())
}

#[test]
fn metadata_errors_are_native_and_unit_kill_switch_reaches_the_original() -> io::Result<()> {
    let f = Fixture::new()?;
    for values in [
        vec!["crontab"],
        vec!["crontab", "show", "--help"],
        vec!["crontab", "sync", "extra"],
        vec!["crontab", "unknown"],
        vec!["crontab", "show", "--unknown"],
    ] {
        f.compare(&args(&values), "1", EXISTING, "", true)?;
    }
    for command in ["show", "sync", "uninstall"] {
        f.reset(EXISTING)?;
        let actual = f
            .command(true, &args(&["crontab", command]), "1")
            .env("RUST_ANYTHING_UNIT_CRONTAB", "original")
            .output()?;
        assert!(actual.status.success());
        assert!(!fs::read(&f.log)?.is_empty());
    }
    Ok(())
}

#[test]
fn output_failure_and_closed_standard_pipe_match_go() -> io::Result<()> {
    let f = Fixture::new()?;
    #[cfg(target_os = "linux")]
    {
        for operation in ["show", "sync", "uninstall"] {
            f.reset(EXISTING)?;
            let expected = f
                .command(false, &args(&["crontab", operation]), "1")
                .stdout(fs::File::options().write(true).open("/dev/full")?)
                .output()?;
            f.reset(EXISTING)?;
            let actual = f
                .command(true, &args(&["crontab", operation]), "1")
                .stdout(fs::File::options().write(true).open("/dev/full")?)
                .output()?;
            assert_eq!(actual.status, expected.status);
            assert_eq!(actual.stderr, expected.stderr);
        }
    }
    // A pipe has no reader before either executable starts, eliminating races.
    for native in [false, true] {
        let (reader, writer) = std::io::pipe()?;
        drop(reader);
        f.reset(EXISTING)?;
        let result = f
            .command(native, &args(&["crontab", "show"]), "1")
            .stdout(writer)
            .output()?;
        assert_eq!(result.status.signal(), Some(libc::SIGPIPE));
    }
    Ok(())
}
