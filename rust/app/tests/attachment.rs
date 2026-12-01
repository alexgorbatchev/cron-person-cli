//! Genuine task-run subprocess and PTY contracts; no reference-free acceptance.

#[path = "support/native.rs"]
mod native_support;

use history_rs::history::{self, Filter, Run};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
use store_rs::store::Store;

const DEADLINE: Duration = Duration::from_secs(30);

struct Fixture {
    root: tempfile::TempDir,
    #[cfg(unix)]
    retain: std::cell::Cell<bool>,
    dir: PathBuf,
    store: PathBuf,
    config: PathBuf,
    fallback: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::Builder::new()
            .prefix("attachment-cli-")
            .tempdir()?;
        let dir = root.path().join("project");
        fs::create_dir(&dir)?;
        fs::write(
            root.path().join(".cronrc"),
            "# hermetic ancestor boundary\n",
        )?;
        fs::write(dir.join(".cronrc"), "VALUE=from-file\n@daily true\n")?;
        let fixture = Self {
            store: root.path().join("state/allowed.json"),
            config: root.path().join("config.json"),
            fallback: root.path().join("fallback.log"),
            root,
            #[cfg(unix)]
            retain: std::cell::Cell::new(false),
            dir,
        };
        Store::new(&fixture.store)
            .and_then(|s| s.allow(&fixture.dir))
            .map_err(io::Error::other)?;
        Ok(fixture)
    }

    fn binary(native: bool) -> PathBuf {
        if native {
            env!("CARGO_BIN_EXE_cron-person").into()
        } else {
            native_support::reference()
        }
    }

    fn program(&self, native: bool) -> PathBuf {
        Self::binary(native)
    }

    fn command(&self, native: bool, words: &[&OsStr], agent: &str) -> Command {
        let mut command = Command::new(self.program(native));
        command
            .args([
                OsStr::new("--store"),
                self.store.as_os_str(),
                OsStr::new("--config"),
                self.config.as_os_str(),
                OsStr::new("task"),
                OsStr::new("run"),
                self.dir.as_os_str(),
                OsStr::new("--"),
            ])
            .args(words)
            .current_dir(self.root.path())
            .env("HOME", self.root.path())
            .env("USERPROFILE", self.root.path())
            .env("SHELL", shell())
            .env("AGENT", agent)
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
            .env("TASK_PID", self.root.path().join("task.pid"))
            .env("RECORDER_PID", self.root.path().join("recorder.pid"))
            .env("RELEASE", self.root.path().join("release"))
            .env_remove("RUST_ANYTHING_UNIT_ATTACHMENT")
            .env_remove("RUST_ANYTHING_UNIT_TASK_RUN");
        native_support::forbid_fallback(&mut command, &self.fallback);
        command
    }

    fn log(&self) -> history::Log {
        history::new(history::dir_for_store(&self.store))
    }
    fn runs(&self) -> io::Result<Vec<Run>> {
        self.log()
            .list(&Filter::default())
            .map_err(io::Error::other)
    }
    fn reset(&self) -> io::Result<()> {
        for path in [
            self.log().root().to_path_buf(),
            self.root.path().join("release"),
            self.root.path().join("task.pid"),
            self.root.path().join("task.pid.break"),
            self.root.path().join("recorder.pid"),
            self.root.path().join("pty-echo"),
        ] {
            let result = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            match result {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn final_run(&self) -> io::Result<Run> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let runs = self.runs()?;
            if runs.len() == 1 && runs[0].status.as_bytes() != b"running" {
                return Ok(runs.into_iter().next().expect("one run"));
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "recorder did not finalize history",
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
    fn no_fallback(&self) -> io::Result<()> {
        assert!(
            native_support::receipt_is_empty(&self.fallback)?,
            "task run used the Go fallback"
        );
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.retain.get() {
            self.root.disable_cleanup(true);
            eprintln!("retained Unix attachment evidence: {:?}", self.root.path());
        }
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

#[derive(Debug)]
struct Observation {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

struct Process<'a> {
    child: Option<Child>,
    implementation: &'static str,
    program: OsString,
    fixture: &'a Fixture,
    out: PathBuf,
    err: PathBuf,
    phase: &'static str,
    #[cfg(unix)]
    cleanup: bool,
    #[cfg(unix)]
    pty: Option<terminal::Output>,
    #[cfg(windows)]
    job: windows::Job,
}

impl<'a> Process<'a> {
    fn spawn(
        fixture: &'a Fixture,
        command: Command,
        stdin: Stdio,
        terminal: bool,
    ) -> io::Result<Self> {
        Self::spawn_with_flags(
            fixture,
            command,
            stdin,
            terminal,
            #[cfg(windows)]
            0,
        )
    }

    fn spawn_with_flags(
        fixture: &'a Fixture,
        mut command: Command,
        stdin: Stdio,
        terminal: bool,
        #[cfg(windows)] creation_flags: u32,
    ) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: each test reaps only its own recorded IDs/groups. Adopt
            // detached recorder descendants so failure cleanup leaves no zombies.
            if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let out = fixture.root.path().join("stdout");
        let err = fixture.root.path().join("stderr");
        command
            .stdin(stdin)
            .stdout(File::create(&out)?)
            .stderr(File::create(&err)?);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            if terminal {
                // SAFETY: pre_exec invokes only async-signal-safe process/TTY
                // syscalls using the child's already-installed stdin descriptor.
                unsafe {
                    command.pre_exec(|| {
                        if libc::setsid() == -1
                            || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1
                            || libc::tcsetpgrp(0, libc::getpid()) == -1
                        {
                            return Err(io::Error::last_os_error());
                        }
                        Ok(())
                    });
                }
            } else {
                command.process_group(0);
            }
        }
        #[cfg(windows)]
        let job = {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;
            let _ = terminal;
            // Assign the child before it can create the detached recorder.
            command.creation_flags(CREATE_SUSPENDED | creation_flags);
            windows::Job::new()?
        };
        let program = command.get_program().to_owned();
        let implementation = if program == fixture.program(true).as_os_str() {
            "native Rust"
        } else if program == fixture.program(false).as_os_str() {
            "current Go"
        } else {
            "fixture command"
        };
        let mut process = Self {
            child: None,
            implementation,
            program,
            fixture,
            out,
            err,
            phase: "spawn",
            #[cfg(unix)]
            cleanup: true,
            #[cfg(unix)]
            pty: None,
            #[cfg(windows)]
            job,
        };
        process.note("spawn")?;
        process.child = Some(command.spawn()?);
        #[cfg(windows)]
        process
            .job
            .start(process.child.as_ref().expect("owned suspended child"))?;
        process.note("spawned")?;
        Ok(process)
    }

    fn note(&mut self, phase: &'static str) -> io::Result<()> {
        self.phase = phase;
        // Direct writes bypass libtest's per-test print capture, so a hung test
        // still identifies its last phase in the hosted harness's raw stderr.
        let mut stderr = io::stderr().lock();
        writeln!(
            stderr,
            "attachment test={:?} phase={phase} implementation={} pid={:?} program={:?} fixture={:?}",
            thread::current().name(),
            self.implementation,
            self.child.as_ref().map(Child::id),
            self.program,
            self.fixture.root.path(),
        )?;
        stderr.flush()
    }

    fn drain_terminal(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(pty) = &mut self.pty {
            pty.drain()?;
        }
        Ok(())
    }

    fn wait(&mut self) -> io::Result<Observation> {
        self.wait_until(Instant::now() + DEADLINE)
    }

    fn wait_until(&mut self, deadline: Instant) -> io::Result<Observation> {
        self.note("wait exit")?;
        let status = loop {
            self.drain_terminal()?;
            if let Some(status) = self.child.as_mut().expect("owned child").try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                #[cfg(unix)]
                self.fixture.retain.set(true);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    self.wait_context(b"foreground exit", None)?,
                ));
            }
            thread::sleep(Duration::from_millis(5));
        };
        // try_wait has already reaped the foreground; never introduce an
        // unbounded second wait, including during destructor cleanup.
        let _ = self.child.take();
        self.drain_terminal()?;
        self.note("exited")?;
        Ok(Observation {
            status,
            stdout: fs::read(&self.out)?,
            stderr: fs::read(&self.err)?,
        })
    }

    fn wait_bytes(&mut self, stderr: bool, expected: &[u8]) -> io::Result<()> {
        self.note(if stderr { "wait stderr" } else { "wait stdout" })?;
        let path = if stderr {
            self.err.clone()
        } else {
            self.out.clone()
        };
        let deadline = Instant::now() + DEADLINE;
        loop {
            self.drain_terminal()?;
            if fs::read(&path)?
                .windows(expected.len())
                .any(|bytes| bytes == expected)
            {
                return Ok(());
            }
            if let Some(status) = self.child.as_mut().expect("owned child").try_wait()? {
                return Err(io::Error::other(self.wait_context(expected, Some(status))?));
            }
            if Instant::now() >= deadline {
                #[cfg(unix)]
                self.fixture.retain.set(true);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    self.wait_context(expected, None)?,
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_context(&self, expected: &[u8], status: Option<ExitStatus>) -> io::Result<String> {
        let stdout = fs::read(&self.out)?;
        let stderr = fs::read(&self.err)?;
        let echo = match fs::read(self.fixture.root.path().join("pty-echo")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(format!(
            "{} attachment {:?}, test={:?}, phase={}, fixture={:?}, pid={:?}, status={status:?}: missing output {:?}; stdout={} bytes {:?}; stderr={} bytes {:?}; pty echo={} bytes {:?}",
            self.implementation,
            self.program,
            thread::current().name(),
            self.phase,
            self.fixture.root.path(),
            self.child.as_ref().map(Child::id),
            String::from_utf8_lossy(expected),
            stdout.len(),
            &stdout[..stdout.len().min(4096)],
            stderr.len(),
            &stderr[..stderr.len().min(4096)],
            echo.len(),
            &echo[..echo.len().min(4096)],
        ))
    }

    fn finished(&mut self) -> io::Result<Run> {
        self.note("wait history")?;
        let run = self.fixture.final_run()?;
        self.note("history finalized")?;
        #[cfg(unix)]
        reap_owned(self.fixture)?;
        #[cfg(unix)]
        {
            self.cleanup = false;
        }
        Ok(run)
    }

    #[cfg(unix)]
    fn stop_unix(&mut self) -> io::Result<()> {
        let mut failures = Vec::new();
        if let Err(error) = self.note("cleanup") {
            failures.push(format!("cleanup diagnostic: {error}"));
        }
        let mut targets = Vec::new();
        if self.cleanup {
            for file in ["task.pid", "recorder.pid"] {
                match read_pid(&self.fixture.root.path().join(file)) {
                    Ok(pid) => targets.extend([-pid, pid]),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => failures.push(format!("read {file}: {error}")),
                }
            }
        }
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(_)) => {}
                Ok(None) => targets.extend([-(child.id() as i32), child.id() as i32]),
                Err(error) => failures.push(format!("foreground status: {error}")),
            }
        }
        targets.sort_unstable();
        targets.dedup();
        // Preserve queued echo before a killed leader can revoke/flush its
        // controlling terminal, and keep draining while exit is in progress.
        let mut drain_failed = false;
        if let Err(error) = self.drain_terminal() {
            failures.push(format!("drain terminal before cleanup: {error}"));
            drain_failed = true;
        }
        for target in &targets {
            // SAFETY: only this fixture's validated IDs and its foreground
            // process group are signaled; no harness or user-shell group.
            if unsafe { libc::kill(*target, libc::SIGKILL) } != 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) {
                    failures.push(format!("kill owned {target}: {error}"));
                }
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.child.is_some() {
            if !drain_failed && let Err(error) = self.drain_terminal() {
                failures.push(format!("drain terminal during cleanup: {error}"));
                drain_failed = true;
            }
            match self.child.as_mut().expect("owned child").try_wait() {
                Ok(Some(_)) => {
                    let _ = self.child.take();
                }
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(None) => {
                    failures.push(
                        self.wait_context(b"foreground cleanup exit", None)
                            .unwrap_or_else(|error| format!("cleanup diagnostic failed: {error}")),
                    );
                    break;
                }
                Err(error) => {
                    failures.push(format!("reap foreground: {error}"));
                    break;
                }
            }
        }
        if self.cleanup
            && let Err(error) = reap_owned_until(self.fixture, deadline)
        {
            failures.push(format!("reap descendants: {error}"));
        }
        for target in targets {
            loop {
                // SAFETY: signal zero only observes the same owned IDs/groups.
                if unsafe { libc::kill(target, 0) } != 0 {
                    let error = io::Error::last_os_error();
                    if error.raw_os_error() != Some(libc::ESRCH) {
                        failures.push(format!("observe owned {target}: {error}"));
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    failures.push(format!("owned process/group {target} survived cleanup"));
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        if failures.is_empty() {
            self.note("cleanup complete")
        } else {
            Err(io::Error::other(failures.join("; ")))
        }
    }
}

impl Drop for Process<'_> {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Evaluate both results: failed job accounting must not bypass
            // termination/reaping of a still-suspended unassigned child.
            let group = self.job.stop();
            let foreground = self.child.as_mut().map(windows::stop_child).transpose();
            if let Err(error) = group.and(foreground.map(|_| ())) {
                let message = format!("owned Windows attachment cleanup failed: {error}");
                if thread::panicking() {
                    eprintln!("{message}");
                } else {
                    panic!("{message}");
                }
            }
        }
        #[cfg(unix)]
        if let Err(error) = self.stop_unix() {
            self.fixture.retain.set(true);
            let message = format!(
                "owned Unix attachment cleanup failed; retained {:?}: {error}",
                self.fixture.root.path(),
            );
            if thread::panicking() {
                eprintln!("{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

#[cfg(unix)]
fn read_pid(path: &Path) -> io::Result<i32> {
    let pid = fs::read_to_string(path)?
        .trim()
        .parse::<i32>()
        .map_err(io::Error::other)?;
    if pid <= 1 {
        return Err(io::Error::other("invalid owned process ID"));
    }
    Ok(pid)
}

#[cfg(unix)]
fn reap_owned(fixture: &Fixture) -> io::Result<()> {
    reap_owned_until(fixture, Instant::now() + DEADLINE)
}

#[cfg(unix)]
fn reap_owned_until(fixture: &Fixture, deadline: Instant) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    for file in ["task.pid", "recorder.pid"] {
        let pid = match read_pid(&fixture.root.path().join(file)) {
            Ok(pid) => pid,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for target in [-pid, pid] {
            loop {
                // SAFETY: wait only this fixture's adopted child or task group.
                let result = unsafe { libc::waitpid(target, std::ptr::null_mut(), libc::WNOHANG) };
                if result == -1 {
                    let error = io::Error::last_os_error();
                    if error.raw_os_error() == Some(libc::ECHILD) {
                        break;
                    }
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(error);
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "owned descendants were not reaped",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (fixture, deadline);
    Ok(())
}

fn same_history(old: &Run, new: &Run) {
    assert_eq!(old.task_id, new.task_id);
    assert_eq!(old.dir, new.dir);
    assert_eq!(old.command, new.command);
    assert_eq!(old.trigger.as_bytes(), b"manual");
    assert_eq!(old.trigger, new.trigger);
    assert_eq!(old.status, new.status);
    assert_eq!(old.exit_code, new.exit_code);
    assert_eq!(old.error, new.error);
    assert_eq!(old.warnings, new.warnings);
    assert_eq!(old.truncated, new.truncated);
    assert!(!new.started_at.is_zero() && !new.finished_at.is_zero());
}

#[test]
fn joins_command_words_records_manual_history_and_preserves_status() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for code in [0, 3, 47] {
        let command = platform(
            &format!("printf '%s|%s' \"$VALUE\" \"$PWD\"; printf oops >&2; exit {code}"),
            &format!(
                "[Console]::Write($env:VALUE + '|' + $pwd.Path); [Console]::Error.Write('oops'); exit {code}"
            ),
        );
        let mut observations = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let mut process = Process::spawn(
                &fixture,
                fixture.command(native, &[&command], "1"),
                Stdio::null(),
                false,
            )?;
            let output = process.wait()?;
            let run = process.finished()?;
            assert_eq!(output.status.code(), Some(code));
            assert_eq!(run.exit_code, Some(i64::from(code)));
            assert_eq!(run.trigger.as_bytes(), b"manual");
            observations.push((output, run));
        }
        assert_eq!(observations[0].0.stdout, observations[1].0.stdout);
        assert_eq!(observations[0].0.stderr, observations[1].0.stderr);
        #[cfg(not(windows))]
        assert_eq!(
            observations[1].0.stdout,
            [
                b"from-file|".as_slice(),
                fixture.dir.as_os_str().as_encoded_bytes()
            ]
            .concat()
        );
        #[cfg(windows)]
        {
            // PowerShell expands Windows temporary-directory 8.3 aliases.
            // The comparison above retains exact paired output bytes.
            let cwd = observations[1]
                .0
                .stdout
                .strip_prefix(b"from-file|")
                .expect("configured environment before the cwd");
            let cwd = std::str::from_utf8(cwd).map_err(io::Error::other)?;
            assert_eq!(Path::new(cwd).canonicalize()?, fixture.dir.canonicalize()?);
        }
        same_history(&observations[0].1, &observations[1].1);
    }
    // Separately exercise the boundary's multiple command-word join.
    fixture.reset()?;
    let words: Vec<&OsStr> = if cfg!(windows) {
        vec![OsStr::new("[Console]::Write("), OsStr::new("'joined')")]
    } else {
        vec![
            OsStr::new("printf"),
            OsStr::new("'%s'"),
            OsStr::new("joined"),
        ]
    };
    let mut process = Process::spawn(
        &fixture,
        fixture.command(true, &words, "0"),
        Stdio::null(),
        false,
    )?;
    assert_eq!(process.wait()?.stdout, b"joined");
    assert_eq!(process.finished()?.trigger.as_bytes(), b"manual");
    fixture.no_fallback()
}

#[test]
fn nonterminal_input_file_and_pipe_reach_the_recorded_task() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for pipe in [false, true] {
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let data = b"hello\nraw\0bytes\n";
            let input = fixture.root.path().join("input");
            fs::write(&input, data)?;
            let command = platform(
                "cat; printf oops >&2; exit 3",
                "$stdinStream = [Console]::OpenStandardInput(); $stdinStream.CopyTo([Console]::OpenStandardOutput()); [Console]::Error.Write('oops'); exit 3",
            );
            let stdin = if pipe {
                Stdio::piped()
            } else {
                Stdio::from(File::open(&input)?)
            };
            let mut process = Process::spawn(
                &fixture,
                fixture.command(native, &[&command], "1"),
                stdin,
                false,
            )?;
            if pipe {
                process
                    .child
                    .as_mut()
                    .expect("owned child")
                    .stdin
                    .take()
                    .expect("piped stdin")
                    .write_all(data)?;
            }
            let output = process.wait()?;
            let run = process.finished()?;
            assert_eq!(output.stdout, data);
            assert_eq!(output.status.code(), Some(3));
            assert_eq!(run.exit_code, Some(3));
            let capture = fs::read(fixture.log().output_path(&run))?;
            results.push((output, run, capture));
        }
        assert_eq!(results[0].0.stderr, results[1].0.stderr);
        for prefix in [b"[out] ".as_slice(), b"[err] "] {
            let stream = |capture: &[u8]| {
                capture
                    .split(|byte| *byte == b'\n')
                    .filter(|line| line.starts_with(prefix))
                    .map(<[u8]>::to_vec)
                    .collect::<Vec<_>>()
            };
            assert_eq!(stream(&results[0].2), stream(&results[1].2));
        }
        same_history(&results[0].1, &results[1].1);
    }
    fixture.no_fallback()
}

#[test]
fn refused_run_and_configuration_failure_remain_recorded() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for refused in [false, true] {
        if refused {
            Store::new(&fixture.store)
                .and_then(|s| s.deny(&fixture.dir))
                .map_err(io::Error::other)?;
        }
        fs::write(&fixture.config, "{")?;
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let command = platform("printf completed", "[Console]::Write('completed')");
            let mut process = Process::spawn(
                &fixture,
                fixture.command(native, &[&command], "1"),
                Stdio::null(),
                false,
            )?;
            let output = process.wait()?;
            let run = process.finished()?;
            assert_eq!(
                run.status.as_bytes(),
                if refused {
                    b"blocked".as_slice()
                } else {
                    b"succeeded"
                }
            );
            assert_eq!(
                output.stdout,
                if refused {
                    b"".as_slice()
                } else {
                    b"completed"
                }
            );
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("using default settings: parsing config")
            );
            results.push((output, run));
        }
        assert_eq!(results[0].0.status, results[1].0.status);
        assert_eq!(results[0].0.stderr, results[1].0.stderr);
        same_history(&results[0].1, &results[1].1);
    }
    fixture.no_fallback()
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::{
        io::Read,
        net::{SocketAddr, TcpStream},
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::{
            Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent, GetConsoleProcessList},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
                JobObjectExtendedLimitInformation, QueryInformationJobObject,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NEW_CONSOLE, CREATE_NEW_PROCESS_GROUP, OpenProcess, OpenThread,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, ResumeThread,
                THREAD_SUSPEND_RESUME, WaitForSingleObject,
            },
        },
    };

    const CLEANUP_DEADLINE: Duration = Duration::from_secs(10);

    fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: callers transfer a fresh successful Win32 handle exactly once.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    pub(super) struct Job(OwnedHandle);

    impl Job {
        pub(super) fn new() -> io::Result<Self> {
            // SAFETY: null attributes create a non-inheritable, unnamed job.
            let job = Self(owned(unsafe {
                CreateJobObjectW(std::ptr::null(), std::ptr::null())
            })?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the live owned job and correctly sized structure remain valid.
            if unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size_of_val(&limits) as u32,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        pub(super) fn start(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are live; the child is still suspended, so it
            // cannot create a recorder outside the job before assignment.
            if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            // Stable std does not expose the primary thread handle. A suspended
            // freshly created process has not run any user code or spawned peers.
            // SAFETY: snapshot arguments are documented constants.
            let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
            let mut entry = THREADENTRY32 {
                dwSize: size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            // SAFETY: entry has its required initialized size and is writable.
            let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
            while found != 0 {
                if entry.th32OwnerProcessID == child.id() {
                    let thread =
                        // SAFETY: this thread belongs to the owned suspended child.
                        owned(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) })?;
                    // SAFETY: assignment succeeded before allowing execution.
                    let count = unsafe { ResumeThread(thread.as_raw_handle()) };
                    return match count {
                        1 => Ok(()),
                        u32::MAX => Err(io::Error::last_os_error()),
                        _ => Err(io::Error::other(format!(
                            "unexpected initial thread suspend count {count}"
                        ))),
                    };
                }
                // SAFETY: snapshot and entry remain live and correctly sized.
                found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                Err(io::Error::other(
                    "suspended child thread absent from snapshot",
                ))
            } else {
                Err(error)
            }
        }

        fn active(&self) -> io::Result<u32> {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: live job, initialized writable output and exact byte size.
            if unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicAccountingInformation,
                    std::ptr::from_mut(&mut info).cast(),
                    size_of_val(&info) as u32,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(info.ActiveProcesses)
        }

        pub(super) fn stop(&self) -> io::Result<()> {
            if self.active()? == 0 {
                return Ok(());
            }
            // SAFETY: the private job contains only this fixture invocation.
            if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let deadline = Instant::now() + CLEANUP_DEADLINE;
            while self.active()? != 0 {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "owned Windows attachment job still contains live processes",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }

        fn observe(&self, pid: u32) -> io::Result<OwnedHandle> {
            // SAFETY: request only query/wait access; retain the handle before
            // cleanup so final absence cannot accidentally inspect a reused PID.
            let process = owned(unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    0,
                    pid,
                )
            })?;
            let mut member = 0;
            // SAFETY: both handles are live and member is a writable BOOL.
            if unsafe {
                IsProcessInJob(process.as_raw_handle(), self.0.as_raw_handle(), &mut member)
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            assert_ne!(member, 0, "fixture PID {pid} escaped its owned Windows job");
            assert!(
                !exited(&process)?,
                "fixture PID {pid} exited before readiness"
            );
            Ok(process)
        }
    }

    fn exited(process: &OwnedHandle) -> io::Result<bool> {
        // SAFETY: process is a live synchronization-capable handle.
        match unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub(super) fn stop_child(child: &mut Child) -> io::Result<()> {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if let Err(error) = child.kill()
            && child.try_wait()?.is_none()
        {
            return Err(error);
        }
        let deadline = Instant::now() + CLEANUP_DEADLINE;
        while child.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "owned Windows attachment foreground was not reaped",
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn wait_exited(process: &OwnedHandle) -> io::Result<()> {
        let deadline = Instant::now() + CLEANUP_DEADLINE;
        while !exited(process)? {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "owned Windows fixture process handle did not signal exit",
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    // Only the isolated console worker uses retention. Existing common/Unix
    // fixtures keep their established cleanup behavior.
    struct RetainedFixture(Option<Fixture>);

    impl RetainedFixture {
        fn new() -> io::Result<Self> {
            Ok(Self(Some(Fixture::new()?)))
        }

        fn fixture(&self) -> &Fixture {
            self.0.as_ref().expect("owned console fixture")
        }

        fn finish(mut self) -> io::Result<()> {
            let fixture = self.0.take().expect("owned console fixture");
            let path = fixture.root.keep();
            fs::remove_dir_all(&path)?;
            assert!(
                !path.exists(),
                "completed console fixture remains: {path:?}"
            );
            Ok(())
        }
    }

    impl Drop for RetainedFixture {
        fn drop(&mut self) {
            if let Some(fixture) = self.0.take() {
                eprintln!(
                    "retained Windows console evidence: {:?}",
                    fixture.root.keep()
                );
            }
        }
    }

    fn console_processes() -> io::Result<Vec<u32>> {
        let mut ids = vec![0; 64];
        for _ in 0..4 {
            // SAFETY: the writable buffer has the advertised number of entries.
            let count = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
            if count == 0 {
                return Err(io::Error::last_os_error());
            }
            if count as usize <= ids.len() {
                ids.truncate(count as usize);
                return Ok(ids);
            }
            ids.resize(count as usize, 0);
        }
        Err(io::Error::other(
            "isolated console membership did not stabilize",
        ))
    }

    fn ctrl_break(process: &Process<'_>, harness: u32) -> io::Result<()> {
        let pid = process.child.as_ref().expect("live group leader").id();
        assert!(pid > 1 && pid != harness && pid != std::process::id());
        let ids = console_processes()?;
        assert!(
            ids.contains(&std::process::id()),
            "worker lacks its own console"
        );
        assert!(!ids.contains(&harness), "harness shares the target console");
        assert!(
            ids.contains(&pid),
            "target is absent from the isolated console"
        );
        let _live = process.job.observe(pid)?;
        // SAFETY: this PID was created with CREATE_NEW_PROCESS_GROUP in this
        // isolated console and is still live in this invocation's private job.
        // Never use group zero: it would broadcast to the entire console.
        if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        eprintln!("sent CTRL_BREAK_EVENT to owned group {pid}");
        Ok(())
    }

    fn wait_empty(job: &Job) -> io::Result<()> {
        let deadline = Instant::now() + CLEANUP_DEADLINE;
        while job.active()? != 0 {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "console shutdown left live owned processes before cleanup",
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn console_contract(case: &str) -> io::Result<()> {
        let retained = RetainedFixture::new()?;
        let fixture = retained.fixture();
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "windows::isolated_console_worker",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("CRON_PERSON_CONSOLE_CASE", case)
            .env(
                "CRON_PERSON_CONSOLE_HARNESS_PID",
                std::process::id().to_string(),
            )
            .env("CRON_PERSON_CONSOLE_EVIDENCE_ROOT", fixture.root.path());
        // A new console isolates the worker from the test runner. Combining
        // NEW_CONSOLE and NEW_PROCESS_GROUP would ignore the group flag.
        let mut worker =
            Process::spawn_with_flags(fixture, command, Stdio::null(), false, CREATE_NEW_CONSOLE)?;
        let result = worker.wait_until(Instant::now() + Duration::from_secs(90))?;
        assert!(result.status.success(), "console worker failed: {result:?}");
        wait_empty(&worker.job)?;
        let completed: serde_json::Value =
            serde_json::from_slice(&fs::read(fixture.root.path().join("completed.json"))?)?;
        assert_eq!(
            completed,
            serde_json::json!({"case": case, "implementations": 2})
        );
        let roots = fs::read_to_string(fixture.root.path().join("roots.jsonl"))?;
        let records = roots
            .lines()
            .map(serde_json::from_str::<serde_json::Value>)
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(records.len(), 2, "both actual implementations must execute");
        for (record, native) in records.iter().zip([false, true]) {
            assert_eq!(record["case"], case);
            assert_eq!(record["native"], native);
            let root = record["root"].as_str().expect("owned fixture path");
            assert!(
                !Path::new(root).exists(),
                "worker did not remove completed root {root:?}"
            );
        }
        drop(worker);
        retained.finish()
    }

    #[test]
    fn ctrl_break_finalizes_exec_without_forced_cleanup() -> io::Result<()> {
        console_contract("exec")
    }

    #[test]
    fn ctrl_break_stops_dashboard_listener_and_process() -> io::Result<()> {
        console_contract("dashboard")
    }

    #[test]
    fn ctrl_break_nonterminal_attachment_finalizes_recorder() -> io::Result<()> {
        console_contract("attachment")
    }

    fn console_command(fixture: &Fixture, native: bool, args: &[&OsStr]) -> Command {
        let mut command = Command::new(fixture.program(native));
        command
            .args([
                OsStr::new("--store"),
                fixture.store.as_os_str(),
                OsStr::new("--config"),
                fixture.config.as_os_str(),
            ])
            .args(args)
            .current_dir(fixture.root.path())
            .env("HOME", fixture.root.path())
            .env("USERPROFILE", fixture.root.path())
            .env("SHELL", shell())
            .env("AGENT", "1")
            .env("RUST_ANYTHING_FALLBACK_LOG", &fixture.fallback)
            .env("TASK_PID", fixture.root.path().join("task.pid"))
            .env("RECORDER_PID", fixture.root.path().join("recorder.pid"))
            .env("RELEASE", fixture.root.path().join("release"))
            .env_remove("RUST_ANYTHING_UNIT_EXECUTION")
            .env_remove("RUST_ANYTHING_UNIT_EXEC")
            .env_remove("RUST_ANYTHING_UNIT_DASHBOARD");
        native_support::forbid_fallback(&mut command, &fixture.fallback);
        command
    }

    fn live_pid(process: &Process<'_>, name: &str) -> io::Result<(u32, OwnedHandle)> {
        let id = fs::read_to_string(process.fixture.root.path().join(name))?
            .trim()
            .parse::<u32>()
            .map_err(io::Error::other)?;
        assert!(id > 1, "invalid fixture process ID in {name}");
        Ok((id, process.job.observe(id)?))
    }

    #[derive(Debug, PartialEq, Eq)]
    struct CancellationObservation {
        status: ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        run: Run,
        capture: Vec<u8>,
    }

    fn cancelled_recording(
        fixture: &Fixture,
        native: bool,
        attachment: bool,
        harness: u32,
    ) -> io::Result<CancellationObservation> {
        // PowerShell's default Ctrl-Break handler enters its debugger and emits
        // the currently executing source location. Give this held test task a
        // deterministic real signal contract instead of normalizing that output.
        let script = OsStr::new(
            r#"$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;

public static class AttachmentConsoleBreak {
    private delegate bool Handler(uint kind);
    private static readonly Handler RootedHandler = OnControl;
    private static string marker;

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetConsoleCtrlHandler(Handler handler, bool add);

    public static void Install(string path) {
        marker = path;
        if (!SetConsoleCtrlHandler(RootedHandler, true)) {
            throw new Win32Exception(Marshal.GetLastWin32Error());
        }
    }

    private static bool OnControl(uint kind) {
        if (kind != 1) return false;
        try {
            File.WriteAllText(marker, "CTRL_BREAK_EVENT");
        } catch {
            Environment.Exit(72);
        }
        Environment.Exit(1);
        return true;
    }
}
'@
[AttachmentConsoleBreak]::Install($env:TASK_PID + '.break')
$recorder = (Get-CimInstance Win32_Process -Filter ('ProcessId = ' + $PID)).ParentProcessId
[IO.File]::WriteAllText($env:TASK_PID, [string]$PID)
[IO.File]::WriteAllText($env:RECORDER_PID, [string]$recorder)
[Console]::Write('console-ready'); [Console]::Out.Flush()
while (-not [IO.File]::Exists($env:RELEASE)) { Start-Sleep -Milliseconds 20 }
[Console]::Write('released')"#,
        );
        let command = if attachment {
            fixture.command(native, &[script], "1")
        } else {
            console_command(
                fixture,
                native,
                &[
                    OsStr::new("exec"),
                    fixture.dir.as_os_str(),
                    OsStr::new("--"),
                    script,
                ],
            )
        };
        let mut process = Process::spawn_with_flags(
            fixture,
            command,
            Stdio::null(),
            false,
            CREATE_NEW_PROCESS_GROUP,
        )?;
        process.wait_bytes(false, b"console-ready")?;
        let foreground = process.child.as_ref().expect("live foreground").id();
        let foreground_handle = process.job.observe(foreground)?;
        let (task, task_handle) = live_pid(&process, "task.pid")?;
        let (recorder, recorder_handle) = live_pid(&process, "recorder.pid")?;
        assert_ne!(task, recorder);
        assert_eq!(recorder == foreground, !attachment);
        let running = fixture.runs()?;
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].status.as_bytes(), b"running");
        assert!(!fixture.root.path().join("release").exists());
        ctrl_break(&process, harness)?;
        let output = process.wait_until(Instant::now() + Duration::from_secs(20))?;
        assert_eq!(
            fs::read(fixture.root.path().join("task.pid.break"))?,
            b"CTRL_BREAK_EVENT",
            "held task did not receive the actual console signal"
        );
        assert_eq!(output.stdout, b"console-ready");
        assert!(!fixture.root.path().join("release").exists());
        let mut run = fixture.final_run()?;
        assert!(!output.status.success(), "canceled task reported success");
        assert_eq!(run.status.as_bytes(), b"failed");
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(run.exit_code, Some(1));
        // Both runners preserve the task's nonzero exit before reporting a
        // cancellation error. The task's signal callback explicitly exits 1.
        assert_eq!(
            run.error.as_bytes(),
            [
                b"task failed in ".as_slice(),
                run.dir.as_bytes(),
                b": exit status 1",
            ]
            .concat(),
            "unexpected canceled-task diagnostic: {run:?}"
        );
        assert_eq!(
            run.trigger.as_bytes(),
            if attachment {
                b"manual".as_slice()
            } else {
                b"cron".as_slice()
            }
        );
        assert!(!run.id.is_empty() && !run.started_at.is_zero() && !run.finished_at.is_zero());
        let capture = fs::read(fixture.log().output_path(&run))?;
        assert!(
            capture
                .windows(b"[out] console-ready".len())
                .any(|bytes| bytes == b"[out] console-ready")
        );
        assert!(
            !capture
                .windows(b"released".len())
                .any(|bytes| bytes == b"released")
        );
        assert!(
            !output
                .stderr
                .windows(b"Also terminate".len())
                .any(|bytes| bytes == b"Also terminate"),
            "nonterminal cancellation must not prompt"
        );
        for handle in [&foreground_handle, &recorder_handle, &task_handle] {
            wait_exited(handle)?;
        }
        wait_empty(&process.job)?;
        if native {
            fixture.no_fallback()?;
        }
        // Only generated identity/time fields differ between the paired invocations.
        run.id = Default::default();
        run.started_at = Default::default();
        run.finished_at = Default::default();
        Ok(CancellationObservation {
            status: output.status,
            stdout: output.stdout,
            stderr: output.stderr,
            run,
            capture,
        })
    }

    fn dashboard_response(address: &SocketAddr, path: &str, token: &str) -> io::Result<Vec<u8>> {
        let mut connection = TcpStream::connect_timeout(address, Duration::from_secs(2))?;
        connection.set_read_timeout(Some(Duration::from_secs(2)))?;
        connection.set_write_timeout(Some(Duration::from_secs(2)))?;
        write!(
            connection,
            "GET {path} HTTP/1.1\r\nHost: {address}\r\nX-Dashboard-Token: {token}\r\nConnection: close\r\n\r\n"
        )?;
        let mut response = Vec::new();
        connection.read_to_end(&mut response)?;
        assert!(
            response.starts_with(b"HTTP/1.1 200 "),
            "dashboard not ready: {response:?}"
        );
        let body = response
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .expect("complete HTTP response")
            + 4;
        assert!(
            response.len() > body,
            "dashboard returned an empty response"
        );
        Ok(response[body..].to_vec())
    }

    fn stopped_dashboard(fixture: &Fixture, native: bool, harness: u32) -> io::Result<()> {
        let command = console_command(
            fixture,
            native,
            &[OsStr::new("dashboard"), OsStr::new("--port=0")],
        );
        let mut process = Process::spawn_with_flags(
            fixture,
            command,
            Stdio::null(),
            false,
            CREATE_NEW_PROCESS_GROUP,
        )?;
        process.wait_bytes(false, b"\n")?;
        let published = fs::read_to_string(&process.out)?;
        let url = published
            .trim()
            .strip_prefix("url: http://")
            .expect("dashboard URL");
        let (address, token) = url.split_once("/#").expect("dashboard token fragment");
        assert!(!token.is_empty());
        let address = address.parse::<SocketAddr>().map_err(io::Error::other)?;
        assert!(address.ip().is_loopback() && address.port() != 0);
        dashboard_response(&address, "/", token)?;
        let directories = dashboard_response(&address, "/api/directories", token)?;
        assert!(!directories.is_empty());
        let handle = process
            .job
            .observe(process.child.as_ref().expect("live dashboard").id())?;
        ctrl_break(&process, harness)?;
        let output = process.wait_until(Instant::now() + Duration::from_secs(7))?;
        assert!(
            output.status.success(),
            "dashboard did not shut down gracefully: {output:?}"
        );
        assert!(
            output.stderr.is_empty(),
            "dashboard shutdown diagnostics: {output:?}"
        );
        assert_eq!(output.stdout, published.as_bytes());
        wait_exited(&handle)?;
        wait_empty(&process.job)?;
        // Repeated short deadlines restart Winsock's connection attempt before
        // it reports the actual refusal. Observe one attempt long enough to
        // distinguish refusal from a timeout; process/job exit is checked above.
        let error = TcpStream::connect_timeout(&address, Duration::from_secs(30))
            .expect_err("dashboard listener survived Ctrl-Break");
        assert_eq!(
            error.kind(),
            io::ErrorKind::ConnectionRefused,
            "dashboard listener did not refuse connections: {error}"
        );
        if native {
            fixture.no_fallback()?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "re-executed only inside an isolated owned Windows console"]
    fn isolated_console_worker() -> io::Result<()> {
        let case = std::env::var("CRON_PERSON_CONSOLE_CASE").map_err(io::Error::other)?;
        assert!(matches!(case.as_str(), "exec" | "dashboard" | "attachment"));
        let harness = std::env::var("CRON_PERSON_CONSOLE_HARNESS_PID")
            .map_err(io::Error::other)?
            .parse::<u32>()
            .map_err(io::Error::other)?;
        assert!(harness > 1 && harness != std::process::id());
        let ids = console_processes()?;
        assert!(ids.contains(&std::process::id()) && !ids.contains(&harness));
        let evidence = std::env::var_os("CRON_PERSON_CONSOLE_EVIDENCE_ROOT")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("missing console evidence root"))?;
        let retained = RetainedFixture::new()?;
        let fixture = retained.fixture();
        let mut observations = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let mut manifest = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(evidence.join("roots.jsonl"))?;
            serde_json::to_writer(
                &mut manifest,
                &serde_json::json!({
                    "case": case, "native": native, "root": fixture.root.path(),
                }),
            )?;
            manifest.write_all(b"\n")?;
            manifest.flush()?;
            if case == "dashboard" {
                stopped_dashboard(fixture, native, harness)?;
            } else {
                observations.push(cancelled_recording(
                    fixture,
                    native,
                    case == "attachment",
                    harness,
                )?);
            }
        }
        if case != "dashboard" {
            assert_eq!(observations.len(), 2);
            assert_eq!(
                observations[0], observations[1],
                "actual Go/native Ctrl-Break behavior"
            );
        }
        retained.finish()?;
        fs::write(
            evidence.join("completed.json"),
            serde_json::to_vec(&serde_json::json!({"case": case, "implementations": 2}))?,
        )?;
        Ok(())
    }

    #[test]
    fn recorder_and_task_tree_are_removed_after_foreground_failure_or_timeout() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let script = OsStr::new(
            "$ErrorActionPreference = 'Stop'; \
             $recorder = (Get-CimInstance Win32_Process -Filter ('ProcessId = ' + $PID)).ParentProcessId; \
             $start = [Diagnostics.ProcessStartInfo]::new(); \
             $start.FileName = $env:SHELL; \
             $start.Arguments = '-NoProfile -NonInteractive -Command Start-Sleep -Seconds 120'; \
             $start.UseShellExecute = $false; $start.CreateNoWindow = $true; \
             $descendant = [Diagnostics.Process]::Start($start); \
             [IO.File]::WriteAllText($env:TASK_PID, [string]$PID); \
             [IO.File]::WriteAllText($env:RECORDER_PID, [string]$recorder); \
             [IO.File]::WriteAllText($env:DESCENDANT_PID, [string]$descendant.Id); \
             [Console]::Write('tree-ready'); [Console]::Out.Flush(); \
             while (-not [IO.File]::Exists($env:RELEASE)) { Start-Sleep -Milliseconds 20 }",
        );
        for (native, kill_foreground) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            fixture.reset()?;
            let descendant_pid = fixture.root.path().join("descendant.pid");
            let mut command = fixture.command(native, &[script], "1");
            command.env("DESCENDANT_PID", &descendant_pid);
            let mut process = Process::spawn(&fixture, command, Stdio::null(), false)?;
            process.wait_bytes(false, b"tree-ready")?;
            let foreground = process.child.as_ref().expect("owned foreground").id();
            let mut ids = vec![foreground];
            for path in [
                fixture.root.path().join("recorder.pid"),
                fixture.root.path().join("task.pid"),
                descendant_pid,
            ] {
                let id = fs::read_to_string(path)?
                    .trim()
                    .parse::<u32>()
                    .map_err(io::Error::other)?;
                assert!(id > 1 && !ids.contains(&id), "distinct live fixture IDs");
                ids.push(id);
            }
            let observed = ids
                .iter()
                .map(|pid| process.job.observe(*pid))
                .collect::<io::Result<Vec<_>>>()?;
            let job_observer = Job(process.job.0.try_clone()?);
            assert!(job_observer.active()? >= ids.len() as u32);
            if kill_foreground {
                process.child.as_mut().expect("owned foreground").kill()?;
                assert!(!process.wait()?.status.success());
                assert!(
                    exited(&observed[0])?,
                    "foreground handle did not signal exit"
                );
            } else {
                // The actual long-lived task must hit the same wait error that
                // aborts ordinary fixtures, without a thirty-second test delay.
                assert_eq!(
                    process
                        .wait_until(Instant::now())
                        .expect_err("live task timeout")
                        .kind(),
                    io::ErrorKind::TimedOut
                );
                assert!(!exited(&observed[0])?, "timed-out foreground ended early");
            }
            for handle in &observed[1..] {
                assert!(
                    !exited(handle)?,
                    "detached fixture process ended before cleanup"
                );
            }
            let runs = fixture.runs()?;
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].status.as_bytes(), b"running");
            if native {
                fixture.no_fallback()?;
            }
            // Exercise the same Drop path used on failure, timeout and panic.
            drop(process);
            assert_eq!(job_observer.active()?, 0, "job retains fixture processes");
            for (pid, handle) in ids.iter().zip(&observed) {
                wait_exited(handle).map_err(|error| {
                    io::Error::other(format!("owned PID {pid} survived fixture cleanup: {error}"))
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
mod terminal {
    use super::*;
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::FileTypeExt;

    const HELD: &str = "printf '%s' $$ > \"$TASK_PID\"; printf '%s' \"$PPID\" > \"$RECORDER_PID\"; printf ready; while [ ! -f \"$RELEASE\" ]; do :; done; printf finished";

    struct Pty {
        master: File,
        slave: File,
    }

    pub(super) struct Output {
        master: File,
        transcript: File,
    }

    impl Output {
        pub(super) fn drain(&mut self) -> io::Result<()> {
            // The PTY master is nonblocking. Bound each pass so terminal output
            // cannot starve foreground-exit/deadline checks.
            let mut bytes = [0; 1024];
            for _ in 0..16 {
                match self.master.read(&mut bytes) {
                    Ok(0) => return Ok(()),
                    Ok(count) => self.transcript.write_all(&bytes[..count])?,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) if error.raw_os_error() == Some(libc::EIO) => {
                        let mut poll = libc::pollfd {
                            fd: self.master.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        };
                        // SAFETY: poll observes one owned, still-live master.
                        // Linux reports EIO for a PTY whose slave has hung up.
                        if unsafe { libc::poll(&mut poll, 1, 0) } == -1 {
                            return Err(io::Error::last_os_error());
                        }
                        if poll.revents & libc::POLLHUP != 0 {
                            return Ok(());
                        }
                        return Err(error);
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(())
        }
    }

    impl Pty {
        fn new() -> io::Result<Self> {
            let (mut master, mut slave) = (-1, -1);
            // SAFETY: openpty initializes both descriptors on success. Each is
            // immediately transferred to exactly one owned file handle.
            if unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == -1
            {
                return Err(io::Error::last_os_error());
            }
            let pty = Self {
                // SAFETY: successful openpty transferred this fresh master descriptor.
                master: File::from(unsafe { OwnedFd::from_raw_fd(master) }),
                // SAFETY: successful openpty transferred this fresh slave descriptor.
                slave: File::from(unsafe { OwnedFd::from_raw_fd(slave) }),
            };
            for file in [&pty.master, &pty.slave] {
                // SAFETY: both owned descriptors remain live here. Only the
                // explicit stdin duplicate should reach the foreground CLI.
                if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            // Establish the canonical input and real echo queue these fixtures require.
            let mut attributes = std::mem::MaybeUninit::<libc::termios>::uninit();
            // SAFETY: tcgetattr initializes the complete termios on success for
            // this owned slave. No other fixture shares its terminal state.
            if unsafe { libc::tcgetattr(pty.slave.as_raw_fd(), attributes.as_mut_ptr()) } == -1 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the successful tcgetattr initialized attributes above.
            let mut attributes = unsafe { attributes.assume_init() };
            attributes.c_lflag |= libc::ICANON | libc::ECHO;
            // SAFETY: attributes is initialized and the owned slave remains live.
            if unsafe { libc::tcsetattr(pty.slave.as_raw_fd(), libc::TCSANOW, &attributes) } == -1 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: only the master and its drain duplicate become
            // nonblocking. The slave retains canonical input and echo behavior.
            let flags = unsafe { libc::fcntl(pty.master.as_raw_fd(), libc::F_GETFL) };
            if flags == -1
                // SAFETY: the owned master is live; set its previously read flags.
                || unsafe {
                    libc::fcntl(
                        pty.master.as_raw_fd(),
                        libc::F_SETFL,
                        flags | libc::O_NONBLOCK,
                    )
                } == -1
            {
                return Err(io::Error::last_os_error());
            }
            Ok(pty)
        }

        fn spawn<'a>(&self, fixture: &'a Fixture, command: Command) -> io::Result<Process<'a>> {
            let output = Output {
                master: self.master.try_clone()?,
                transcript: File::create(fixture.root.path().join("pty-echo"))?,
            };
            let mut process = Process::spawn(fixture, command, self.stdin()?, true)?;
            process.pty = Some(output);
            process.note("PTY drain attached")?;
            Ok(process)
        }

        fn send(&mut self, process: &mut Process<'_>, mut bytes: &[u8]) -> io::Result<()> {
            process.note("send terminal input")?;
            let deadline = Instant::now() + DEADLINE;
            while !bytes.is_empty() {
                process.drain_terminal()?;
                match self.master.write(bytes) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(count) => bytes = &bytes[count..],
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(error),
                }
                if !bytes.is_empty() && Instant::now() >= deadline {
                    process.fixture.retain.set(true);
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        process.wait_context(b"terminal input accepted", None)?,
                    ));
                }
            }
            Ok(())
        }
        fn stdin(&self) -> io::Result<Stdio> {
            Ok(self.slave.try_clone()?.into())
        }
    }

    fn owned_ids(fixture: &Fixture) -> io::Result<(i32, i32)> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            match (
                read_pid(&fixture.root.path().join("task.pid")),
                read_pid(&fixture.root.path().join("recorder.pid")),
            ) {
                (Ok(task), Ok(recorder)) => return Ok((task, recorder)),
                (Err(error), _) | (_, Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(error);
                }
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "task IDs not published",
                ));
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn held_echo_session<'a>(fixture: &'a Fixture, pty: &mut Pty) -> io::Result<Process<'a>> {
        let mut command = Command::new("/bin/sh");
        command
            .args([
                "-c",
                "printf echo-ready; IFS= read -r line; printf 'accepted:%s' \"$line\"; while [ ! -f \"$RELEASE\" ]; do :; done",
            ])
            .current_dir(fixture.root.path())
            .env("RELEASE", fixture.root.path().join("release"));
        let mut process = pty.spawn(fixture, command)?;
        process.wait_bytes(false, b"echo-ready")?;
        let pid = process.child.as_ref().expect("owned session leader").id() as i32;
        // SAFETY: query only this fixture's directly owned live foreground.
        assert_eq!(unsafe { libc::getsid(pid) }, pid);
        pty.send(&mut process, b"queued-echo-exit\n")?;
        process.note("wait queued terminal echo")?;
        let deadline = Instant::now() + DEADLINE;
        loop {
            // Darwin's FIONREAD counts slave input, which the shell may already
            // have consumed. Master read readiness observes the real echo queue
            // without draining the bytes that cleanup must preserve.
            let mut readiness = libc::pollfd {
                fd: pty.master.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: poll receives one initialized entry for the owned master.
            if unsafe { libc::poll(&mut readiness, 1, 0) } == -1 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if readiness.revents & libc::POLLIN != 0 {
                break;
            }
            if readiness.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(io::Error::other(
                    "owned PTY closed before queuing terminal echo",
                ));
            }
            if Instant::now() >= deadline {
                fixture.retain.set(true);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    process.wait_context(b"real queued terminal echo", None)?,
                ));
            }
            // Do not drain here: prove echo really reached the master queue
            // before allowing the fixture's normal polling to consume it.
            thread::sleep(Duration::from_millis(5));
        }
        Ok(process)
    }

    fn retained_echo(fixture: &Fixture, pty: &Pty) -> io::Result<()> {
        assert!(pty.master.metadata()?.file_type().is_char_device());
        assert!(
            fs::read(fixture.root.path().join("pty-echo"))?
                .windows(b"queued-echo-exit".len())
                .any(|bytes| bytes == b"queued-echo-exit"),
            "session leader exited without retaining its real echoed input",
        );
        Ok(())
    }

    #[test]
    fn queued_terminal_echo_is_drained_before_session_leader_exit() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let mut pty = Pty::new()?;
        let mut process = held_echo_session(&fixture, &mut pty)?;
        process.wait_bytes(false, b"accepted:queued-echo-exit")?;
        fs::write(fixture.root.path().join("release"), "exit")?;
        let output = process.wait()?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"echo-readyaccepted:queued-echo-exit");
        assert!(output.stderr.is_empty(), "{output:?}");
        retained_echo(&fixture, &pty)
    }

    #[test]
    fn queued_terminal_echo_is_drained_during_owned_failure_cleanup() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let mut pty = Pty::new()?;
        let process = held_echo_session(&fixture, &mut pty)?;
        let pid = process.child.as_ref().expect("owned session leader").id() as i32;
        let cleanup = Instant::now();
        // Model an assertion/timeout before release: the destructor must kill,
        // drain and reap the owned session without depending on closing the PTY.
        drop(process);
        assert!(cleanup.elapsed() < Duration::from_secs(12));
        assert!(!fixture.root.path().join("release").exists());
        // SAFETY: observe only the directly owned, already-reaped foreground.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
        retained_echo(&fixture, &pty)
    }

    #[test]
    fn partial_stdout_and_stderr_arrive_before_the_task_finishes() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let command = "printf '%s' $$ > \"$TASK_PID\"; printf '%s' \"$PPID\" > \"$RECORDER_PID\"; printf ready; printf partial-error >&2; while [ ! -f \"$RELEASE\" ]; do :; done; printf finished";
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let mut process = Process::spawn(
                &fixture,
                fixture.command(native, &[OsStr::new(command)], "1"),
                Stdio::null(),
                false,
            )?;
            // No newline or task exit may be required to flush either stream.
            process.wait_bytes(false, b"ready")?;
            process.wait_bytes(true, b"partial-error")?;
            assert!(
                process
                    .child
                    .as_mut()
                    .expect("owned child")
                    .try_wait()?
                    .is_none()
            );
            let live = fixture.runs()?;
            assert_eq!(live.len(), 1);
            assert_eq!(live[0].status.as_bytes(), b"running");
            fs::write(fixture.root.path().join("release"), "finish")?;
            let output = process.wait()?;
            let run = process.finished()?;
            assert!(output.status.success());
            assert_eq!(output.stdout, b"readyfinished");
            assert_eq!(output.stderr, b"partial-error");
            let capture = fs::read(fixture.log().output_path(&run))?;
            let mut lines = capture
                .split_inclusive(|byte| *byte == b'\n')
                .collect::<Vec<_>>();
            lines.sort_unstable();
            assert_eq!(
                lines,
                [
                    b"[err] partial-error\n".as_slice(),
                    b"[out] readyfinished\n"
                ]
            );
            results.push((output, run));
        }
        assert_eq!(results[0].0.status, results[1].0.status);
        assert_eq!(results[0].0.stdout, results[1].0.stdout);
        assert_eq!(results[0].0.stderr, results[1].0.stderr);
        same_history(&results[0].1, &results[1].1);
        fixture.no_fallback()
    }

    #[test]
    fn real_terminal_interrupt_yes_or_second_interrupt_terminates_recorder() -> io::Result<()> {
        let fixture = Fixture::new()?;
        for answer in [b"y\n".as_slice(), b" YES \n", b"\x03"] {
            let mut results = Vec::new();
            for native in [false, true] {
                fixture.reset()?;
                let mut pty = Pty::new()?;
                let mut process =
                    pty.spawn(&fixture, fixture.command(native, &[OsStr::new(HELD)], "1"))?;
                process.wait_bytes(false, b"ready")?;
                let (_, recorder) = owned_ids(&fixture)?;
                let foreground = process.child.as_ref().expect("owned child").id() as i32;
                // SAFETY: these are this fixture's live process IDs.
                assert_eq!(unsafe { libc::getsid(recorder) }, recorder);
                // SAFETY: foreground is this fixture's live process ID.
                assert_ne!(unsafe { libc::getsid(foreground) }, recorder);
                pty.send(&mut process, b"\x03")?;
                process.wait_bytes(true, b"\nAlso terminate the task? [y/N] ")?;
                pty.send(&mut process, answer)?;
                let output = process.wait()?;
                let run = process.finished()?;
                assert_eq!(output.status.code(), Some(143));
                assert_eq!(run.status.as_bytes(), b"failed");
                assert_eq!(
                    run.exit_code, None,
                    "signal termination has no normal task exit code"
                );
                assert!(!output.stdout.windows(8).any(|bytes| bytes == b"finished"));
                results.push((output, run));
            }
            assert_eq!(results[0].0.stdout, results[1].0.stdout);
            assert_eq!(results[0].0.stderr, results[1].0.stderr);
            same_history(&results[0].1, &results[1].1);
        }
        fixture.no_fallback()
    }

    #[test]
    fn detach_preserves_live_lock_run_id_capture_and_final_history() -> io::Result<()> {
        let fixture = Fixture::new()?;
        for agent in ["0", "1"] {
            for answer in [b"n\n".as_slice(), b"\n", b"\x04"] {
                let mut results = Vec::new();
                for native in [false, true] {
                    fixture.reset()?;
                    let mut pty = Pty::new()?;
                    let mut process = pty.spawn(
                        &fixture,
                        fixture.command(native, &[OsStr::new(HELD)], agent),
                    )?;
                    process.wait_bytes(false, b"ready")?;
                    owned_ids(&fixture)?;
                    pty.send(&mut process, b"\x03")?;
                    process.wait_bytes(true, b"\nAlso terminate the task? [y/N] ")?;
                    pty.send(&mut process, answer)?;
                    let mut output = process.wait()?;
                    assert!(output.status.success(), "{output:?}");
                    let runs = fixture.runs()?;
                    assert_eq!(runs.len(), 1);
                    assert_eq!(
                        runs[0].status.as_bytes(),
                        b"running",
                        "liveness must come from the recorder's held lock"
                    );
                    let id = String::from_utf8(runs[0].id.as_bytes().to_vec())
                        .map_err(io::Error::other)?;
                    assert!(String::from_utf8_lossy(&output.stderr).contains(&id));
                    assert_eq!(output.stdout, b"ready");
                    if agent == "1" {
                        assert!(
                            String::from_utf8_lossy(&output.stderr)
                                .contains("detached: true\nrun_id: ")
                        );
                    } else {
                        assert!(
                            String::from_utf8_lossy(&output.stderr)
                                .contains("Follow it with: cron-person task log --follow ")
                        );
                    }
                    // The foreground is gone before this output exists. Its
                    // broken relay pipes must not kill the independent capture.
                    fs::write(fixture.root.path().join("release"), "finish")?;
                    let run = process.finished()?;
                    assert_eq!(run.status.as_bytes(), b"succeeded");
                    let capture = fs::read(fixture.log().output_path(&run))?;
                    assert_eq!(capture, b"[out] readyfinished\n");
                    output.stderr = String::from_utf8(output.stderr)
                        .map_err(io::Error::other)?
                        .replace(&id, "<run-id>")
                        .into_bytes();
                    results.push((output, run, capture));
                }
                assert_eq!(results[0].0.stderr, results[1].0.stderr);
                assert_eq!(results[0].2, results[1].2);
                same_history(&results[0].1, &results[1].1);
            }
        }
        fixture.no_fallback()
    }

    #[test]
    fn terminal_lines_and_recovered_eof_reach_the_prompt_without_hanging() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let command = concat!(
            "printf '%s' $$ > \"$TASK_PID\" || exit 1; ",
            "printf '%s' \"$PPID\" > \"$RECORDER_PID\" || exit 1; ",
            "printf ready; read line; printf 'got:%s' \"$line\"; cat; printf eof; ",
            "while [ ! -f \"$RELEASE\" ]; do :; done; printf finished",
        );
        for native in [false, true] {
            fixture.reset()?;
            let mut pty = Pty::new()?;
            let mut process = pty.spawn(
                &fixture,
                fixture.command(native, &[OsStr::new(command)], "1"),
            )?;
            // Redirection creates PID files before printf fills them. Wait for
            // the task to publish both IDs before reading or sending input.
            process.wait_bytes(false, b"ready")?;
            owned_ids(&fixture)?;
            pty.send(&mut process, b"hello\n")?;
            process.wait_bytes(false, b"got:hello")?;
            pty.send(&mut process, b"\x04")?;
            process.wait_bytes(false, b"eof")?;
            pty.send(&mut process, b"\x03")?;
            process.wait_bytes(true, b"Also terminate the task?")?;
            pty.send(&mut process, b"n\n")?;
            assert!(process.wait()?.status.success());
            fs::write(fixture.root.path().join("release"), "finish")?;
            assert_eq!(process.finished()?.status.as_bytes(), b"succeeded");
        }
        fixture.no_fallback()
    }

    #[test]
    fn nonterminal_interrupt_and_terminal_term_or_hup_cancel_without_prompt() -> io::Result<()> {
        let fixture = Fixture::new()?;
        for (terminal, signal) in [
            (false, libc::SIGINT),
            (true, libc::SIGTERM),
            (true, libc::SIGHUP),
        ] {
            let mut results = Vec::new();
            for native in [false, true] {
                fixture.reset()?;
                let pty = Pty::new()?;
                let command = fixture.command(native, &[OsStr::new(HELD)], "1");
                let mut process = if terminal {
                    pty.spawn(&fixture, command)?
                } else {
                    Process::spawn(&fixture, command, Stdio::null(), false)?
                };
                process.wait_bytes(false, b"ready")?;
                let pid = process.child.as_ref().expect("owned child").id() as i32;
                // SAFETY: send only to this test's foreground attachment.
                if unsafe { libc::kill(pid, signal) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                let output = process.wait()?;
                let run = process.finished()?;
                assert_eq!(output.status.code(), Some(143));
                assert!(!String::from_utf8_lossy(&output.stderr).contains("Also terminate"));
                assert_eq!(run.status.as_bytes(), b"failed");
                results.push((output, run));
            }
            assert_eq!(results[0].0.stderr, results[1].0.stderr);
            same_history(&results[0].1, &results[1].1);
        }
        fixture.no_fallback()
    }

    #[test]
    fn externally_killed_recorder_retains_signal_status_and_context() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let mut process = Process::spawn(
                &fixture,
                fixture.command(native, &[OsStr::new(HELD)], "1"),
                Stdio::null(),
                false,
            )?;
            process.wait_bytes(false, b"ready")?;
            let (task, recorder) = owned_ids(&fixture)?;
            // SAFETY: kill only fixture-owned processes. Killing the recorder
            // does not itself cancel its task, so terminate that group as well.
            if unsafe { libc::kill(recorder, libc::SIGKILL) } != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: task is this fixture's validated task process-group leader.
            unsafe {
                libc::kill(-task, libc::SIGKILL);
            }
            let output = process.wait()?;
            assert_eq!(output.status.code(), Some(137));
            assert_eq!(
                output.stderr,
                b"ERR: task recorder failed: signal: killed\n"
            );
            let run = process.finished()?;
            assert_eq!(run.status.as_bytes(), b"interrupted");
            results.push(output);
        }
        assert_eq!(results[0].status, results[1].status);
        fixture.no_fallback()
    }

    #[test]
    fn recorder_finishing_during_confirmation_clears_the_prompt_line() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            let mut pty = Pty::new()?;
            let mut process =
                pty.spawn(&fixture, fixture.command(native, &[OsStr::new(HELD)], "1"))?;
            process.wait_bytes(false, b"ready")?;
            owned_ids(&fixture)?;
            pty.send(&mut process, b"\x03")?;
            process.wait_bytes(true, b"Also terminate the task?")?;
            fs::write(fixture.root.path().join("release"), "finish")?;
            let output = process.wait()?;
            let run = process.finished()?;
            assert!(output.status.success());
            assert_eq!(output.stdout, b"readyfinished");
            assert_eq!(output.stderr, b"\nAlso terminate the task? [y/N] \n");
            results.push(run);
        }
        same_history(&results[0], &results[1]);
        fixture.no_fallback()
    }

    #[test]
    fn unavailable_history_detaches_without_an_id_and_does_not_stop_the_task() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            fs::create_dir_all(fixture.log().root().parent().expect("history parent"))?;
            fs::write(fixture.log().root(), "unavailable history")?;
            let mut pty = Pty::new()?;
            let mut process =
                pty.spawn(&fixture, fixture.command(native, &[OsStr::new(HELD)], "0"))?;
            process.wait_bytes(false, b"ready")?;
            let (_, recorder) = owned_ids(&fixture)?;
            pty.send(&mut process, b"\x03")?;
            process.wait_bytes(true, b"Also terminate the task?")?;
            pty.send(&mut process, b"n\n")?;
            let output = process.wait()?;
            assert!(output.status.success());
            assert_eq!(output.stderr, b"\nAlso terminate the task? [y/N] [INFO] The task keeps running in the background. Find it with: cron-person task history\n");
            fs::write(fixture.root.path().join("release"), "finish")?;
            let deadline = Instant::now() + DEADLINE;
            loop {
                #[cfg(target_os = "linux")]
                {
                    reap_owned(&fixture)?;
                }
                // SAFETY: this recorder belongs to the fixture and is reaped
                // above on Linux, or by the OS's adopter on macOS.
                if unsafe { libc::kill(recorder, 0) } == -1 {
                    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "unrecorded detached task did not finish",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
            process.cleanup = false;
            assert!(fixture.root.path().join("release").exists());
            results.push(output);
        }
        assert_eq!(results[0].stderr, results[1].stderr);
        fixture.no_fallback()
    }

    #[test]
    fn early_leader_exit_still_waits_for_its_term_ignoring_descendant() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let descendant = fixture.root.path().join("descendant.pid");
        let command = "printf '%s' $$ > \"$TASK_PID\"; printf '%s' \"$PPID\" > \"$RECORDER_PID\"; trap 'exit 0' TERM; /bin/sh -c 'trap \"\" TERM; printf \"%s\" $$ > \"$DESCENDANT_PID\"; while :; do :; done' </dev/null >/dev/null 2>&1 & while [ ! -s \"$DESCENDANT_PID\" ]; do :; done; printf ready; wait";
        let mut results = Vec::new();
        for native in [false, true] {
            fixture.reset()?;
            if descendant.exists() {
                fs::remove_file(&descendant)?;
            }
            let mut cmd = fixture.command(native, &[OsStr::new(command)], "1");
            cmd.env("DESCENDANT_PID", &descendant);
            let mut process = Process::spawn(&fixture, cmd, Stdio::null(), false)?;
            process.wait_bytes(false, b"ready")?;
            let descendant_pid = read_pid(&descendant)?;
            let foreground = process.child.as_ref().expect("owned child").id();
            let cancelled = Instant::now();
            // SAFETY: interrupt only the foreground process under test.
            if unsafe { libc::kill(foreground as i32, libc::SIGTERM) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let output = process.wait()?;
            let run = process.finished()?;
            assert!(
                cancelled.elapsed() >= Duration::from_secs(10),
                "pending default-grace escalation was abandoned"
            );
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(run.status.as_bytes(), b"failed");
            assert_eq!(run.exit_code, None);
            assert!(String::from_utf8_lossy(run.error.as_bytes()).contains("context canceled"));
            // SAFETY: all fixture task-group children were reaped by finished.
            assert_eq!(unsafe { libc::kill(descendant_pid, 0) }, -1);
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
            results.push((output, run));
        }
        assert_eq!(results[0].0.stderr, results[1].0.stderr);
        same_history(&results[0].1, &results[1].1);
        fixture.no_fallback()
    }
}
