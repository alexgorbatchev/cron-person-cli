//! Real CLI/process contracts. Hosted runs must supply a genuine Go reference.

#[path = "support/native.rs"]
mod native_support;

use history_rs::history::{self, Filter, Run};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use store_rs::store::Store;

struct Fixture {
    root: tempfile::TempDir,
    dir: PathBuf,
    store: PathBuf,
    config: PathBuf,
    fallback: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::Builder::new()
            .prefix("execution-cli-")
            .tempdir()?;
        let dir = root.path().join("project");
        fs::create_dir(&dir)?;
        fs::write(root.path().join(".cronrc"), "# ancestor boundary\n")?;
        fs::write(dir.join(".cronrc"), "VALUE=from-file\n@daily true\n")?;
        let fixture = Self {
            store: root.path().join("state/allowed.json"),
            config: root.path().join("config.json"),
            fallback: root.path().join("fallback.log"),
            root,
            dir,
        };
        fixture.approve()?;
        Ok(fixture)
    }

    fn approve(&self) -> io::Result<()> {
        Store::new(&self.store)
            .and_then(|store| store.allow(&self.dir))
            .map(|_| ())
            .map_err(io::Error::other)
    }

    fn binary(native: bool) -> PathBuf {
        if native {
            env!("CARGO_BIN_EXE_cron-person").into()
        } else {
            native_support::reference()
        }
    }

    fn command(&self, native: bool, args: &[&OsStr], agent: &str) -> Command {
        let mut cmd = Command::new(Self::binary(native));
        cmd.args([
            OsStr::new("--store"),
            self.store.as_os_str(),
            OsStr::new("--config"),
            self.config.as_os_str(),
        ])
        .args(args)
        .env("HOME", self.root.path())
        .env("USERPROFILE", self.root.path())
        .env("AGENT", agent)
        .env("SHELL", shell())
        .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
        .env_remove("RUST_ANYTHING_UNIT_EXECUTION")
        .env_remove("RUST_ANYTHING_UNIT_EXEC")
        .current_dir(self.root.path())
        .stdin(Stdio::null());
        native_support::forbid_fallback(&mut cmd, &self.fallback);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        cmd
    }

    fn exec(&self, native: bool, command: &OsStr, flags: &[&OsStr], agent: &str) -> Command {
        let mut args = vec![OsStr::new("exec")];
        args.extend_from_slice(flags);
        args.extend([self.dir.as_os_str(), OsStr::new("--"), command]);
        self.command(native, &args, agent)
    }

    fn log(&self) -> history::Log {
        history::new(history::dir_for_store(&self.store))
    }

    fn runs(&self) -> io::Result<Vec<Run>> {
        self.log()
            .list(&Filter::default())
            .map_err(io::Error::other)
    }

    fn clear_history(&self) -> io::Result<()> {
        match fs::remove_dir_all(self.log().root()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn no_fallback(&self) -> io::Result<()> {
        assert!(
            native_support::receipt_is_empty(&self.fallback)?,
            "exec used the Go fallback"
        );
        Ok(())
    }

    fn paired(&self, command: &OsStr, flags: &[&OsStr], agent: &str) -> io::Result<(Output, Run)> {
        self.paired_with(command, flags, agent, |_| {})
    }

    fn paired_with(
        &self,
        command: &OsStr,
        flags: &[&OsStr],
        agent: &str,
        mut configure: impl FnMut(&mut Command),
    ) -> io::Result<(Output, Run)> {
        let mut results = Vec::new();
        for native in [false, true] {
            self.clear_history()?;
            let mut child = self.exec(native, command, flags, agent);
            configure(&mut child);
            let output = child.output()?;
            let mut runs = self.runs()?;
            assert_eq!(runs.len(), 1, "{native:?}: {output:?}");
            let run = runs.remove(0);
            assert!(!run.id.is_empty());
            assert!(!run.started_at.is_zero());
            assert!(!run.finished_at.is_zero());
            let capture = fs::read(self.log().output_path(&run))?;
            results.push((output, run, capture));
        }
        let (old, before, before_capture) = &results[0];
        let (new, after, after_capture) = &results[1];
        assert_eq!(old.status, new.status);
        assert_eq!(old.stdout, new.stdout);
        assert_eq!(old.stderr, new.stderr);
        assert_eq!(before.task_id, after.task_id);
        assert_eq!(before.dir, after.dir);
        assert_eq!(before.command, after.command);
        assert_eq!(before.trigger, after.trigger);
        assert_eq!(before.status, after.status);
        assert_eq!(before.exit_code, after.exit_code);
        assert_eq!(before.error, after.error);
        assert_eq!(before.warnings, after.warnings);
        assert_eq!(before.truncated, after.truncated);
        assert_eq!(before_capture, after_capture);
        self.no_fallback()?;
        let (output, run, _) = results.pop().expect("two executions recorded");
        Ok((output, run))
    }
}

#[cfg(unix)]
fn shell() -> OsString {
    "/bin/sh".into()
}
#[cfg(windows)]
fn shell() -> OsString {
    PathBuf::from(std::env::var_os("SystemRoot").expect("Windows SystemRoot"))
        .join("System32/WindowsPowerShell/v1.0/powershell.exe")
        .into_os_string()
}
fn platform(unix: &str, windows: &str) -> OsString {
    if cfg!(windows) {
        windows.into()
    } else {
        unix.into()
    }
}

fn without_home(command: &mut Command) {
    for name in ["HOME", "USERPROFILE", "XDG_STATE_HOME", "XDG_CONFIG_HOME"] {
        command.env_remove(name);
    }
}

#[test]
fn records_real_environment_cwd_default_trigger_and_child_exit() -> io::Result<()> {
    let f = Fixture::new()?;
    let command = platform(
        "printf '%s|%s' \"$VALUE\" \"$PWD\"",
        "[Console]::Write($env:VALUE + '|' + $pwd.Path)",
    );
    for agent in ["0", "1"] {
        let (output, run) = f.paired(&command, &[], agent)?;
        assert!(output.status.success());
        #[cfg(not(windows))]
        assert_eq!(
            output.stdout,
            [
                b"from-file|".as_slice(),
                f.dir.as_os_str().as_encoded_bytes()
            ]
            .concat()
        );
        #[cfg(windows)]
        {
            // PowerShell expands the temporary root's 8.3 alias. The paired
            // check above retains exact Go/Rust bytes; this checks cwd identity.
            let cwd = output
                .stdout
                .strip_prefix(b"from-file|")
                .expect("configured environment before the cwd");
            let cwd = std::str::from_utf8(cwd).map_err(io::Error::other)?;
            assert_eq!(Path::new(cwd).canonicalize()?, f.dir.canonicalize()?);
        }
        assert_eq!(run.trigger.as_bytes(), b"cron");
        assert_eq!(run.status.as_bytes(), b"succeeded");
        assert_eq!(run.exit_code, Some(0));
        let command = platform(
            "printf failed >&2; exit 7",
            "[Console]::Error.Write('failed'); exit 7",
        );
        let (output, run) = f.paired(&command, &[], agent)?;
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(run.exit_code, Some(7));
        assert_eq!(run.status.as_bytes(), b"failed");
    }
    Ok(())
}

#[test]
fn refusals_are_recorded_before_execution() -> io::Result<()> {
    for failure in ["unauthorized", "changed", "missing", "orphan", "invalid"] {
        let f = Fixture::new()?;
        match failure {
            "unauthorized" => Store::new(&f.store)
                .and_then(|store| store.deny(&f.dir))
                .map_err(io::Error::other)?,
            "changed" => fs::write(f.dir.join(".cronrc"), "# changed\n")?,
            "missing" => {
                Store::new(&f.store)
                    .and_then(|store| store.deny(&f.dir))
                    .map_err(io::Error::other)?;
                fs::remove_file(f.dir.join(".cronrc"))?;
            }
            "orphan" => fs::remove_dir_all(&f.dir)?,
            "invalid" => {
                let data = b"* * * * invalid\n";
                fs::write(f.dir.join(".cronrc"), data)?;
                // Characterize a previously persisted approval whose current
                // snapshot is invalid, without asking Allow to approve it.
                let mut records: serde_json::Value = serde_json::from_slice(&fs::read(&f.store)?)?;
                records[0]["hash"] = store_rs::store::compute_hash(data).into();
                fs::write(&f.store, serde_json::to_vec(&records)?)?;
            }
            _ => unreachable!(),
        }
        let command = platform(
            "touch executed",
            "New-Item executed -ItemType File | Out-Null",
        );
        let (output, run) = f.paired(&command, &[], "1")?;
        assert_eq!(output.status.code(), Some(1), "{failure}");
        assert_eq!(run.status.as_bytes(), b"blocked", "{failure}");
        assert!(!f.dir.join("executed").exists());
    }
    Ok(())
}

#[test]
fn configuration_fallback_warns_manual_runs_and_always_records_warning() -> io::Result<()> {
    let f = Fixture::new()?;
    fs::write(&f.config, "{\"unknown\":1}")?;
    for agent in ["0", "1"] {
        for trigger in ["cron", "manual"] {
            let flags = [OsStr::new("--trigger"), OsStr::new(trigger)];
            let (output, run) = f.paired(
                &platform("printf done", "[Console]::Write('done')"),
                &flags,
                agent,
            )?;
            assert!(output.status.success());
            assert_eq!(output.stdout, b"done");
            assert_eq!(output.stderr.is_empty(), trigger == "cron");
            assert_eq!(run.trigger.as_bytes(), trigger.as_bytes());
            assert_eq!(run.warnings.len(), 1);
            assert!(
                run.warnings[0]
                    .as_bytes()
                    .starts_with(b"using default settings: ")
            );
        }
    }
    Ok(())
}

#[test]
fn missing_home_refuses_default_store_before_task_or_history_creation() -> io::Result<()> {
    let f = Fixture::new()?;
    let approval = fs::read(&f.store)?;
    let marker = f.root.path().join("executed");
    let command = platform(
        "printf ran > \"$EXECUTION_MARKER\"",
        "[IO.File]::WriteAllText($env:EXECUTION_MARKER, 'ran')",
    );
    for agent in ["0", "1"] {
        let mut outputs = Vec::new();
        for native in [false, true] {
            let mut child = f.exec(
                native,
                &command,
                &[OsStr::new("--store"), OsStr::new("")],
                agent,
            );
            without_home(&mut child);
            let output = child.env("EXECUTION_MARKER", &marker).output()?;
            assert_eq!(output.status.code(), Some(1), "{native}: {output:?}");
            assert!(output.stdout.is_empty(), "{native}: {output:?}");
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("resolving store path: resolving user home directory: "),
                "{native}: {output:?}"
            );
            assert!(!marker.exists(), "{native}: task ran without a store path");
            assert!(
                f.runs()?.is_empty(),
                "{native}: run started before path resolution"
            );
            assert!(!f.log().root().exists());
            assert_eq!(fs::read(&f.store)?, approval);
            outputs.push(output);
        }
        assert_eq!(outputs[0].status, outputs[1].status);
        assert_eq!(outputs[0].stdout, outputs[1].stdout);
        assert_eq!(outputs[0].stderr, outputs[1].stderr);
    }
    f.no_fallback()
}

#[test]
fn missing_home_config_path_uses_defaults_and_records_the_warning() -> io::Result<()> {
    let f = Fixture::new()?;
    let command = platform("printf completed", "[Console]::Write('completed')");
    for agent in ["0", "1"] {
        for trigger in ["cron", "manual"] {
            let (output, run) = f.paired_with(
                &command,
                &[
                    OsStr::new("--config"),
                    OsStr::new(""),
                    OsStr::new("--trigger"),
                    OsStr::new(trigger),
                ],
                agent,
                without_home,
            )?;
            assert!(output.status.success(), "{output:?}");
            assert_eq!(output.stdout, b"completed");
            assert_eq!(run.trigger.as_bytes(), trigger.as_bytes());
            assert_eq!(run.status.as_bytes(), b"succeeded");
            assert_eq!(run.exit_code, Some(0));
            assert!(run.error.as_bytes().is_empty());
            assert_eq!(run.warnings.len(), 1);
            let warning = run.warnings[0].as_bytes();
            assert!(warning.starts_with(
                b"using default settings: resolving config path: resolving user home directory: "
            ));
            if trigger == "manual" {
                let prefix = if agent == "1" {
                    b"WARN: ".as_slice()
                } else {
                    b"[WARN] ".as_slice()
                };
                assert_eq!(output.stderr, [prefix, warning, b"\n"].concat());
            } else {
                assert!(output.stderr.is_empty());
            }
            assert_eq!(fs::read(f.log().output_path(&run))?, b"[out] completed\n");
        }
    }
    Ok(())
}

#[test]
fn reports_existing_run_id_without_recreating_detached_file() -> io::Result<()> {
    let f = Fixture::new()?;
    let id = f.root.path().join("run-id");
    for native in [false, true] {
        for exists in [true, false] {
            f.clear_history()?;
            if exists {
                fs::write(&id, "obsolete longer contents that must be truncated")?;
            }
            let output = f
                .exec(
                    native,
                    &if exists {
                        platform(
                            "cat \"$RUN_ID_FILE\"",
                            "[Console]::Write([IO.File]::ReadAllText($env:RUN_ID_FILE))",
                        )
                    } else {
                        platform("printf ran", "[Console]::Write('ran')")
                    },
                    &[OsStr::new("--run-id-file"), id.as_os_str()],
                    "1",
                )
                .env("RUN_ID_FILE", &id)
                .output()?;
            assert!(output.status.success(), "{output:?}");
            let run = f.runs()?.remove(0);
            if exists {
                assert_eq!(
                    output.stdout,
                    run.id.as_bytes(),
                    "ID must be published before the task starts"
                );
                assert_eq!(fs::read(&id)?, run.id.as_bytes());
                fs::remove_file(&id)?;
            } else {
                assert!(!id.exists());
            }
        }
    }
    f.no_fallback()
}

#[test]
fn run_id_failure_is_reported_after_child_and_keeps_its_exit_status() -> io::Result<()> {
    let f = Fixture::new()?;
    for code in [0, 9] {
        let command = platform(
            &format!("printf completed; exit {code}"),
            &format!("[Console]::Write('completed'); exit {code}"),
        );
        let (output, run) = f.paired(
            &command,
            &[OsStr::new("--run-id-file"), f.root.path().as_os_str()],
            "1",
        )?;
        assert_eq!(output.stdout, b"completed");
        assert_eq!(output.status.code(), Some(if code == 0 { 1 } else { code }));
        assert!(String::from_utf8_lossy(&output.stderr).contains("reporting run ID:"));
        assert_eq!(run.exit_code, Some(i64::from(code)));
    }
    Ok(())
}

#[test]
fn invalid_arguments_do_not_create_history() -> io::Result<()> {
    let f = Fixture::new()?;
    for extra in [
        vec![],
        vec![f.dir.as_os_str()],
        vec![
            OsStr::new("--trigger=invalid"),
            f.dir.as_os_str(),
            OsStr::new("true"),
        ],
    ] {
        let mut args = vec![OsStr::new("exec")];
        args.extend(extra);
        let old = f.command(false, &args, "1").output()?;
        let new = f.command(true, &args, "1").output()?;
        assert_eq!(old.status, new.status);
        assert_eq!(old.stdout, new.stdout);
        assert_eq!(old.stderr, new.stderr);
        assert!(f.runs()?.is_empty());
    }
    f.no_fallback()
}

#[test]
fn command_arguments_join_with_spaces_without_requoting() -> io::Result<()> {
    let f = Fixture::new()?;
    let mut results = Vec::new();
    for native in [false, true] {
        f.clear_history()?;
        let parts = if cfg!(windows) {
            vec![
                OsStr::new("[Console]::Write("),
                OsStr::new("'left right'"),
                OsStr::new(")"),
            ]
        } else {
            vec![
                OsStr::new("printf"),
                OsStr::new("'%s %s'"),
                OsStr::new("left"),
                OsStr::new("right"),
            ]
        };
        let mut args = vec![OsStr::new("exec"), f.dir.as_os_str(), OsStr::new("--")];
        args.extend(parts);
        let output = f.command(native, &args, "1").output()?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"left right");
        results.push(f.runs()?.remove(0).command);
    }
    assert_eq!(results[0], results[1]);
    f.no_fallback()
}

#[test]
fn stdin_and_output_cap_are_real_streams() -> io::Result<()> {
    let f = Fixture::new()?;
    let input = b"input\0\xff\n";
    for native in [false, true] {
        f.clear_history()?;
        let mut child = f
            .exec(
                native,
                &platform(
                    "cat",
                    "[Console]::OpenStandardInput().CopyTo([Console]::OpenStandardOutput())",
                ),
                &[],
                "1",
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().expect("piped stdin").write_all(input)?;
        let output = child.wait_with_output()?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, input);
        let run = f.runs()?.remove(0);
        assert_eq!(
            fs::read(f.log().output_path(&run))?,
            [b"[out] ".as_slice(), input].concat()
        );
    }
    fs::write(&f.config, "{\"history\":{\"max_run_mb\":1}}")?;
    let command = platform(
        "yes x | head -c 1100000",
        "[Console]::Write(('x' + \"`n\") * 550000)",
    );
    let (output, run) = f.paired(&command, &[], "1")?;
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), 1_100_000);
    assert!(run.truncated);
    let capture = fs::read(f.log().output_path(&run))?;
    assert!(capture.ends_with(b"[cron-person] output truncated after 1048576 bytes\n"));
    assert!(capture.len() < (1 << 20) + 100);
    f.no_fallback()
}

#[test]
fn configured_retention_prunes_old_runs_but_zero_disables_it() -> io::Result<()> {
    let f = Fixture::new()?;
    let command = platform("printf retained", "[Console]::Write('retained')");
    for native in [false, true] {
        for enabled in [true, false] {
            f.clear_history()?;
            fs::write(
                &f.config,
                if enabled {
                    b"{\"history\":{\"retention_days\":1,\"max_size_mb\":0}}".as_slice()
                } else {
                    b"{\"history\":{\"retention_days\":0,\"max_size_mb\":0}}".as_slice()
                },
            )?;
            let time = history::Time::parse("2000-01-01T00:00:00Z").map_err(io::Error::other)?;
            let old = Run {
                id: "20000101T000000.000000Z-old".into(),
                task_id: history::task_id(
                    f.dir.as_os_str().as_encoded_bytes(),
                    command.as_encoded_bytes(),
                )
                .into(),
                dir: f.dir.as_os_str().as_encoded_bytes().to_vec().into(),
                command: command.as_encoded_bytes().to_vec().into(),
                trigger: "cron".into(),
                status: "succeeded".into(),
                started_at: time.clone(),
                finished_at: time,
                exit_code: Some(0),
                ..Run::default()
            };
            let path = f.log().output_path(&old);
            let run_dir = path.parent().expect("run directory");
            fs::create_dir_all(run_dir)?;
            fs::write(&path, "[out] prior output\n")?;
            fs::write(
                run_dir.join("meta.json"),
                old.json().map_err(io::Error::other)?,
            )?;
            let output = f.exec(native, &command, &[], "1").output()?;
            assert!(output.status.success(), "{output:?}");
            assert_eq!(path.exists(), !enabled);
            assert_eq!(f.runs()?.len(), if enabled { 1 } else { 2 });
        }
    }
    f.no_fallback()
}

#[test]
fn history_failure_is_reported_after_the_task_runs() -> io::Result<()> {
    let f = Fixture::new()?;
    let mut results = Vec::new();
    for native in [false, true] {
        f.clear_history()?;
        fs::write(f.log().root(), "not a history directory")?;
        let output = f
            .exec(
                native,
                &platform("printf executed", "[Console]::Write('executed')"),
                &[],
                "1",
            )
            .output()?;
        fs::remove_file(f.log().root())?;
        assert_eq!(output.stdout, b"executed");
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("recording run"));
        results.push(output);
    }
    assert_eq!(results[0].stderr, results[1].stderr);
    f.no_fallback()
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::{
        os::unix::{ffi::OsStringExt, process::ExitStatusExt},
        process::Child,
        thread,
        time::{Duration, Instant},
    };

    struct Process {
        child: Option<Child>,
        task: PathBuf,
        descendant: PathBuf,
    }
    impl Process {
        fn wait(&mut self) -> io::Result<Output> {
            let deadline = Instant::now() + Duration::from_secs(30);
            while self
                .child
                .as_mut()
                .expect("owned child")
                .try_wait()?
                .is_none()
            {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "exec did not finish",
                    ));
                }
                thread::sleep(Duration::from_millis(10));
            }
            self.child.take().expect("owned child").wait_with_output()
        }

        fn stop(&mut self) {
            if self.child.is_none() {
                return;
            }
            for path in [&self.task, &self.descendant] {
                if let Ok(pid) = fs::read_to_string(path)
                    .and_then(|s| s.trim().parse::<i32>().map_err(io::Error::other))
                {
                    // SAFETY: only invocation-owned task IDs from this fixture.
                    unsafe {
                        libc::kill(-pid, libc::SIGKILL);
                        libc::kill(pid, libc::SIGKILL);
                    }
                    #[cfg(target_os = "linux")]
                    // SAFETY: pid identifies only this fixture's adopted child.
                    unsafe {
                        libc::waitpid(pid, std::ptr::null_mut(), 0);
                    }
                }
            }
            if let Some(child) = &mut self.child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn wait_file(path: &Path) -> io::Result<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match fs::read(path) {
                Ok(bytes) if !bytes.is_empty() => return Ok(bytes),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "fixture did not become ready",
                ));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn raw_command_and_directory_bytes_survive_cli_join() -> io::Result<()> {
        let mut f = Fixture::new()?;
        let command = OsString::from_vec(b"printf '\xff'".to_vec());
        let (output, run) = f.paired(&command, &[], "1")?;
        assert_eq!(output.stdout, b"\xff");
        assert_eq!(
            run.command.text(),
            String::from_utf8_lossy(command.as_encoded_bytes())
        );
        assert_eq!(
            run.task_id.text(),
            history::task_id(
                f.dir.as_os_str().as_encoded_bytes(),
                command.as_encoded_bytes()
            )
        );
        let raw_dir = f.root.path().join(OsString::from_vec(b"raw-\xff".to_vec()));
        match fs::rename(&f.dir, &raw_dir) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
                eprintln!("host rejected raw directory fixture: {error}");
                return Ok(());
            }
            Err(error) => return Err(error),
        }
        f.dir = raw_dir;
        let (output, run) = f.paired(&command, &[], "1")?;
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.contains(&0xff));
        assert_eq!(run.status.as_bytes(), b"blocked");
        assert_eq!(
            run.dir.text(),
            String::from_utf8_lossy(f.dir.as_os_str().as_encoded_bytes())
        );
        Ok(())
    }

    #[test]
    fn child_signal_remains_typed() -> io::Result<()> {
        let f = Fixture::new()?;
        let (output, run) = f.paired(OsStr::new("kill -TERM $$"), &[], "1")?;
        assert_eq!(output.status.code(), Some(128 + libc::SIGTERM));
        assert_eq!(run.status.as_bytes(), b"failed");
        assert_eq!(run.exit_code, None);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn run_id_write_failure_preserves_completed_capture_and_task_outcome() -> io::Result<()> {
        use std::os::unix::fs::FileTypeExt;

        let f = Fixture::new()?;
        let id = Path::new("/dev/full");
        assert!(fs::metadata(id)?.file_type().is_char_device());
        for agent in ["0", "1"] {
            for code in [0, 9] {
                let command = format!("printf first; printf last; exit {code}");
                let (output, run) = f.paired(
                    OsStr::new(&command),
                    &[OsStr::new("--run-id-file"), id.as_os_str()],
                    agent,
                )?;
                assert_eq!(output.stdout, b"firstlast");
                assert_eq!(output.status.code(), Some(if code == 0 { 1 } else { code }));
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("reporting run ID: write /dev/full: no space left on device")
                );
                assert_eq!(run.exit_code, Some(i64::from(code)));
                assert_eq!(
                    run.status.as_bytes(),
                    if code == 0 {
                        b"succeeded".as_slice()
                    } else {
                        b"failed".as_slice()
                    }
                );
                assert_eq!(run.error.as_bytes().is_empty(), code == 0);
                if code != 0 {
                    assert!(run.error.as_bytes().ends_with(b"exit status 9"));
                }
                assert!(run.warnings.is_empty());
                assert_eq!(fs::read(f.log().output_path(&run))?, b"[out] firstlast\n");
            }
        }
        Ok(())
    }

    #[test]
    fn signals_cancel_and_finalize_the_recording_after_descendant_escalation() -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: adopting only this test process's orphaned descendants
            // permits explicit waitpid cleanup of its known fixture PIDs.
            if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            let f = Fixture::new()?;
            let task = f.root.path().join("task.pid");
            let descendant = f.root.path().join("descendant.pid");
            let ready = f.root.path().join("ready");
            let mut statuses = Vec::new();
            for native in [false, true] {
                f.clear_history()?;
                for path in [&task, &descendant, &ready] {
                    if path.exists() {
                        fs::remove_file(path)?;
                    }
                }
                let script = "echo $$ > \"$TASK_PID\"; trap 'exit 0' TERM; (trap '' TERM; echo ready > \"$READY\"; while :; do :; done) >/dev/null 2>&1 & echo $! > \"$DESCENDANT_PID\"; wait";
                let child = f
                    .exec(native, OsStr::new(script), &[], "1")
                    .env("TASK_PID", &task)
                    .env("DESCENDANT_PID", &descendant)
                    .env("READY", &ready)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                let mut child = Process {
                    child: Some(child),
                    task: task.clone(),
                    descendant: descendant.clone(),
                };
                eprintln!("waiting for cancellation fixture: native={native}, signal={signal}");
                if let Err(error) = wait_file(&ready) {
                    eprintln!(
                        "readiness failed: native={native}, signal={signal}, recorder_status={:?}, task={:?}, descendant={:?}, history={:?}",
                        child.child.as_mut().expect("owned child").try_wait(),
                        fs::read(&task),
                        fs::read(&descendant),
                        f.runs()
                    );
                    child.stop();
                    let output = child.child.take().expect("owned child").wait_with_output();
                    eprintln!("recorder output after owned cleanup: {output:?}");
                    return Err(error);
                }
                let id = child.child.as_ref().expect("owned child").id() as i32;
                // SAFETY: this is the invocation-owned recorder, not the task group.
                assert_eq!(unsafe { libc::kill(id, signal) }, 0);
                let output = child.wait()?;
                let descendant_pid = String::from_utf8(wait_file(&descendant)?)
                    .map_err(io::Error::other)?
                    .trim()
                    .parse::<i32>()
                    .map_err(io::Error::other)?;
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    #[cfg(target_os = "linux")]
                    // SAFETY: only the invocation-owned orphaned descendant.
                    if unsafe { libc::waitpid(descendant_pid, std::ptr::null_mut(), libc::WNOHANG) }
                        == descendant_pid
                    {
                        break;
                    }
                    // SAFETY: signal zero probes only the known fixture PID.
                    if unsafe { libc::kill(descendant_pid, 0) } == -1
                        && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
                    {
                        break;
                    }
                    if Instant::now() >= deadline {
                        // SAFETY: a failed acceptance check still cleans its own descendant.
                        unsafe {
                            libc::kill(descendant_pid, libc::SIGKILL);
                        }
                        #[cfg(target_os = "linux")]
                        // SAFETY: wait only for this fixture's adopted descendant.
                        unsafe {
                            libc::waitpid(descendant_pid, std::ptr::null_mut(), 0);
                        }
                        return Err(io::Error::other(
                            "descendant survived recorder cancellation",
                        ));
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(
                    output.status.signal(),
                    None,
                    "recorder died before finalizing"
                );
                let run = f.runs()?.remove(0);
                assert_eq!(run.status.as_bytes(), b"failed");
                assert!(!run.finished_at.is_zero());
                assert_eq!(
                    run.error.as_bytes().ends_with(b"context canceled"),
                    output.status.code() == Some(1)
                );
                statuses.push((output.status, output.stderr, run.exit_code, run.error));
            }
            assert_eq!(statuses[0], statuses[1]);
            f.no_fallback()?;
        }
        Ok(())
    }

    #[test]
    fn broken_stdout_keeps_capturing_until_completion() -> io::Result<()> {
        let f = Fixture::new()?;
        for native in [false, true] {
            f.clear_history()?;
            let mut descriptors = [-1; 2];
            // SAFETY: writable two-element array receives the pipe descriptors.
            if unsafe { libc::pipe(descriptors.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            use std::os::fd::FromRawFd;
            // SAFETY: each fresh descriptor is adopted exactly once.
            let reader = unsafe { fs::File::from_raw_fd(descriptors[0]) };
            // SAFETY: the fresh pipe writer descriptor is adopted exactly once.
            let writer = unsafe { fs::File::from_raw_fd(descriptors[1]) };
            drop(reader);
            let output = f
                .exec(
                    native,
                    OsStr::new("printf first; sleep 0.05; printf last"),
                    &[],
                    "1",
                )
                .stdout(Stdio::from(writer))
                .output()?;
            assert!(output.status.success(), "{output:?}");
            let run = f.runs()?.remove(0);
            assert_eq!(run.status.as_bytes(), b"succeeded");
            assert_eq!(fs::read(f.log().output_path(&run))?, b"[out] firstlast\n");
        }
        f.no_fallback()
    }
}
