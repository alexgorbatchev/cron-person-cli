//! Native history application contracts shared by every supported host.
//! Compare the actual Go CLI on every host, including Windows Local rendering.

use history_rs::history::{self, Recording, Run, StartOptions, TaskError, Time};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(10);
const COMMAND: &str = "echo 'portable ñ % capture'";
const RAW_OUTPUT: &[u8] = b"[out] first\n[err] raw-\xff\0\r\n[out] last";

struct Fixture {
    root: tempfile::TempDir,
    home: PathBuf,
    other: PathBuf,
    store: PathBuf,
    fallback: PathBuf,
    original: PathBuf,
    preserve: Arc<AtomicBool>,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::Builder::new()
            .prefix("history-portable-")
            .tempdir()?;
        let home = root.path().join("home ñ");
        let other = home.join("other project");
        fs::create_dir_all(&other)?;
        fs::write(home.join(".cronrc"), "# fixture boundary\n")?;
        fs::write(other.join(".cronrc"), "# fixture boundary\n")?;
        let original = std::env::var_os("HISTORY_GO_REFERENCE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/cron-person-go-reference")
            });
        if !original.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("actual Go reference missing: {}", original.display()),
            ));
        }
        let fallback = root.path().join("fallback.log");
        fs::write(&fallback, b"")?;
        Ok(Self {
            store: root.path().join("allowed.json"),
            original,
            home,
            other,
            fallback,
            root,
            preserve: Arc::new(AtomicBool::new(false)),
        })
    }

    fn log(&self) -> history::Log {
        history::new(history::dir_for_store(&self.store))
    }

    fn spawn(&self, native: bool, arguments: &[&OsStr], agent: &str) -> io::Result<Reader> {
        let files = tempfile::Builder::new()
            .prefix(if native { "rust-reader-" } else { "go-reader-" })
            .tempdir_in(self.root.path())?;
        let stdout = files.path().join("stdout");
        let stderr = files.path().join("stderr");
        let binary = if native {
            Path::new(env!("CARGO_BIN_EXE_cron-person"))
        } else {
            &self.original
        };
        let child = Command::new(binary)
            .arg("--store")
            .arg(&self.store)
            .args(arguments)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("TZ", "UTC")
            .env("AGENT", agent)
            .env_remove("RUST_ANYTHING_UNIT_HISTORY")
            .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
            // A fallback must fail without creating an unowned Go reader child.
            .env(
                "CRON_PERSON_GO_REFERENCE",
                self.root.path().join("absent-go-fallback"),
            )
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
            .stdin(Stdio::null())
            .stdout(fs::File::create(&stdout)?)
            .stderr(fs::File::create(&stderr)?)
            .spawn()?;
        Ok(Reader {
            child,
            stdout,
            stderr,
            label: format!("{} {arguments:?}", if native { "Rust" } else { "Go" }),
            _files: files,
            preserve: Arc::clone(&self.preserve),
        })
    }

    fn no_fallback(&self) -> io::Result<()> {
        assert!(
            fs::read(&self.fallback)?.is_empty(),
            "native history/log invoked the original"
        );
        Ok(())
    }

    fn compare(&self, arguments: &[&OsStr], agent: &str) -> io::Result<Output> {
        fs::write(&self.fallback, b"")?;
        let expected = self.spawn(false, arguments, agent)?.collect()?;
        let actual = self.spawn(true, arguments, agent)?.collect()?;
        same(&expected, &actual);
        self.no_fallback()?;
        Ok(actual)
    }

    fn persist(&self, index: usize, dir: &Path, status: &str) -> io::Result<Run> {
        let started = Time::parse("2020-01-01T00:00:00.123456789Z").map_err(io::Error::other)?;
        let run = Run {
            id: format!("20200101T000000.{index:06}Z-portable").into(),
            task_id: history::task_id(dir.as_os_str().as_encoded_bytes(), COMMAND).into(),
            dir: dir.as_os_str().as_encoded_bytes().to_vec().into(),
            command: COMMAND.into(),
            trigger: "manual".into(),
            status: status.into(),
            started_at: started.clone(),
            finished_at: if status == "running" {
                Time::default()
            } else {
                started.add_nanos(3_456_789_123)
            },
            exit_code: match status {
                "failed" => Some(7),
                "succeeded" => Some(0),
                _ => None,
            },
            error: if status == "failed" {
                "portable fixture failure".into()
            } else {
                Default::default()
            },
            warnings: vec!["warning ñ".into()],
            truncated: status == "blocked",
        };
        let output = self.log().output_path(&run);
        let run_dir = output
            .parent()
            .ok_or_else(|| io::Error::other("run parent"))?;
        let task_dir = run_dir
            .parent()
            .ok_or_else(|| io::Error::other("task parent"))?;
        fs::create_dir_all(run_dir)?;
        fs::write(
            run_dir.join("meta.json"),
            run.json().map_err(io::Error::other)?,
        )?;
        fs::write(
            task_dir.join("task.json"),
            serde_json::to_vec(&serde_json::json!({"dir": dir, "command": COMMAND}))?,
        )?;
        fs::write(output, RAW_OUTPUT)?;
        Ok(run)
    }

    fn start(&self, command: &str) -> io::Result<Recording> {
        self.log()
            .start(StartOptions {
                dir: self.home.as_os_str().as_encoded_bytes().to_vec().into(),
                command: command.into(),
                trigger: "manual".into(),
                ..StartOptions::default()
            })
            .map_err(io::Error::other)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if self.preserve.load(Ordering::SeqCst) {
            self.root.disable_cleanup(true);
            eprintln!(
                "preserved history fixture after unverifiable reader shutdown: {}",
                self.root.path().display()
            );
        }
    }
}

// These commands only read history; they never run a task or spawn descendants.
// Files avoid blocking pipe readers or platform-specific reader threads.
struct Reader {
    child: Child,
    stdout: PathBuf,
    stderr: PathBuf,
    label: String,
    _files: tempfile::TempDir,
    preserve: Arc<AtomicBool>,
}

impl Reader {
    fn diagnostic(&self) -> String {
        format!(
            "{} pid {}; stdout={:?}; stderr={:?}",
            self.label,
            self.child.id(),
            fs::read(&self.stdout),
            fs::read(&self.stderr)
        )
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, self.diagnostic()));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_bytes(&mut self, needle: &[u8]) -> io::Result<()> {
        let deadline = Instant::now() + WAIT;
        loop {
            if contains(&fs::read(&self.stdout)?, needle) {
                return Ok(());
            }
            if self.child.try_wait()?.is_some() {
                return Err(io::Error::other(self.diagnostic()));
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, self.diagnostic()));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn collect(mut self) -> io::Result<Output> {
        let status = self.wait()?;
        Ok(Output {
            status,
            stdout: fs::read(&self.stdout)?,
            stderr: fs::read(&self.stderr)?,
        })
    }

    fn terminate(mut self) -> io::Result<Output> {
        self.stop()?;
        self.collect()
    }

    fn stop(&mut self) -> io::Result<ExitStatus> {
        let probe_error = match self.child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => None,
            Err(error) => Some(error),
        };
        let killed = self.child.kill();
        let status = self.wait();
        if let Some(error) = probe_error {
            return Err(io::Error::other(format!(
                "initial reader probe failed: {error}; kill={killed:?}; wait={status:?}; {}",
                self.diagnostic()
            )));
        }
        status.map_err(|error| {
            io::Error::other(format!(
                "reader shutdown unverified: {error}; kill={killed:?}; {}",
                self.diagnostic()
            ))
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            self._files.disable_cleanup(true);
            self.preserve.store(true, Ordering::SeqCst);
            let message = format!(
                "reader cleanup failed: {error}; preserved captures at {}",
                self._files.path().display()
            );
            if thread::panicking() {
                eprintln!("{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

fn args<'a>(values: &[&'a str]) -> Vec<&'a OsStr> {
    values.iter().map(|value| OsStr::new(*value)).collect()
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|part| part == needle)
}

fn same(expected: &Output, actual: &Output) {
    assert_eq!(actual.status, expected.status);
    assert_eq!(actual.stdout, expected.stdout);
    assert_eq!(actual.stderr, expected.stderr);
}

#[test]
fn empty_history_and_invalid_selection_match_the_actual_go_cli() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for agent in ["0", "1"] {
        for values in [
            vec!["task", "history"],
            vec!["task", "history", "--task=missing", "--limit=0"],
        ] {
            assert!(fixture.compare(&args(&values), agent)?.status.success());
        }
        for values in [
            vec!["task", "log", "20200101T000000.000000Z-absent"],
            vec!["task", "log", "not-a-run"],
            vec!["task", "history", "--limit=-1"],
            vec!["task", "log", "missing", "--tail=-1"],
        ] {
            assert!(!fixture.compare(&args(&values), agent)?.status.success());
        }
    }
    Ok(())
}

#[test]
fn human_local_history_and_log_match_go_at_calendar_and_dst_boundaries() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let run = fixture.persist(0, &fixture.home, "blocked")?;
    let id = run.id.text();
    let meta = fixture
        .log()
        .output_path(&run)
        .parent()
        .unwrap()
        .join("meta.json");
    let mut wire: serde_json::Value = serde_json::from_slice(&fs::read(&meta)?)?;
    for date in [
        "0000-01-01T00:00:00Z",
        "1800-07-01T00:00:00Z",
        "2020-03-08T06:59:59Z",
        "2020-03-08T07:00:00Z",
        "2020-11-01T06:00:00Z",
        "9999-12-31T23:59:59-24:60",
    ] {
        wire["started_at"] = date.into();
        wire["finished_at"] = "0001-01-01T00:00:00Z".into();
        let before = serde_json::to_vec(&wire)?;
        fs::write(&meta, &before)?;
        for agent in ["0", "1"] {
            for argv in [vec!["task", "history"], vec!["task", "log", &id]] {
                assert!(fixture.compare(&args(&argv), agent)?.status.success());
            }
        }
        assert_eq!(fs::read(&meta)?, before);
    }
    Ok(())
}

#[test]
fn populated_agent_history_preserves_selection_limits_and_raw_logs() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut runs = Vec::new();
    for index in 0..25 {
        let status = match index {
            0 => "failed",
            1 => "blocked",
            2 => "running",
            _ => "succeeded",
        };
        let dir = if index % 2 == 0 {
            &fixture.home
        } else {
            &fixture.other
        };
        runs.push(fixture.persist(index, dir, status)?);
    }
    for agent in ["1", " YES "] {
        let output = fixture.compare(&args(&["task", "history"]), agent)?;
        assert!(output.status.success());
        assert_eq!(
            output
                .stdout
                .split(|byte| *byte == b'\n')
                .filter(|line| line.starts_with(b"id: "))
                .count(),
            20
        );
        let task = runs[0].task_id.text();
        for values in [
            vec!["task", "history", "--limit=0"],
            vec!["task", "history", "--limit=1", "--limit=2"],
            vec!["task", "history", "--task", &task, "--limit=0"],
            vec!["task", "history", "--task=absent"],
            vec!["task", "history", "."],
        ] {
            assert!(fixture.compare(&args(&values), agent)?.status.success());
        }
        assert!(
            fixture
                .compare(
                    &[
                        OsStr::new("task"),
                        OsStr::new("history"),
                        fixture.other.as_os_str()
                    ],
                    agent,
                )?
                .status
                .success()
        );
        for run in &runs[..4] {
            let id = run.id.text();
            for tail in ["0", "1", "2"] {
                let output =
                    fixture.compare(&args(&["task", "log", &id, "--tail", tail]), agent)?;
                assert!(output.status.success());
                if tail == "0" {
                    assert!(contains(&output.stdout, RAW_OUTPUT));
                }
            }
            let output = fixture.compare(&args(&["task", "log", &id, "--follow"]), agent)?;
            assert!(output.status.success());
            assert!(contains(&output.stdout, b"final_status: "));
            if run.status.as_bytes() == b"running" {
                assert!(contains(&output.stdout, b"final_status: interrupted\n"));
            }
        }
    }
    Ok(())
}

#[test]
fn real_recordings_preserve_failure_refusal_streams_and_liveness() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for outcome in ["succeeded", "failed", "blocked"] {
        let recording = fixture.start(outcome)?;
        let id = recording.id().text();
        let running = fixture.compare(&args(&["task", "log", &id]), "1")?;
        assert!(running.status.success());
        assert!(contains(&running.stdout, b"status: running\n"));
        recording.warn("portable warning ñ");
        if outcome != "blocked" {
            recording
                .stdout()
                .write_all(b"first\nraw-\xff\0\r\npartial")?;
            recording.stderr().write_all(b"diagnostic\n")?;
        }
        match outcome {
            "failed" => recording.finish(Some(&TaskError::exit("exit status 7", 7))),
            "blocked" => recording.reject("directory has not been allowed"),
            _ => recording.finish(None),
        }
        .map_err(io::Error::other)?;
        let result = fixture.compare(&args(&["task", "log", &id]), "1")?;
        assert!(result.status.success());
        if outcome != "blocked" {
            assert!(contains(&result.stdout, b"[out] raw-\xff\0\r\n"));
            assert!(contains(&result.stdout, b"[out] partial\n"));
            assert!(contains(&result.stdout, b"[err] diagnostic\n"));
        }
        let followed = fixture.compare(&args(&["task", "log", &id, "--follow"]), "1")?;
        assert!(followed.status.success());
        assert!(contains(
            &followed.stdout,
            format!("final_status: {outcome}\n").as_bytes()
        ));
    }
    Ok(())
}

#[test]
fn missing_and_unreadable_captures_preserve_actual_log_results() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let run = fixture.persist(0, &fixture.home, "succeeded")?;
    let output = fixture.log().output_path(&run);
    let id = run.id.text();
    fs::remove_file(&output)?;
    for follow in ["--follow=false", "--follow=true"] {
        assert!(
            !fixture
                .compare(&args(&["task", "log", &id, follow]), "1")?
                .status
                .success()
        );
    }
    fs::create_dir(&output)?;
    for follow in ["--follow=false", "--follow=true"] {
        for tail in ["0", "1"] {
            assert!(
                !fixture
                    .compare(&args(&["task", "log", &id, follow, "--tail", tail]), "1")?
                    .status
                    .success()
            );
        }
    }
    fs::remove_dir(&output)?;
    fs::write(&output, b"[out] restored\n")?;
    assert!(
        fixture
            .compare(&args(&["task", "log", &id]), "1")?
            .status
            .success()
    );
    Ok(())
}

#[test]
fn live_follow_observes_appends_before_completion_and_reaps_both_readers() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for tail in ["0", "1"] {
        let recording = fixture.start("portable live follow")?;
        recording.stdout().write_all(b"early\nbefore\n")?;
        let id = recording.id().text();
        let mut readers = Vec::new();
        for native in [false, true] {
            readers.push(fixture.spawn(
                native,
                &args(&["task", "log", &id, "-f", "--tail", tail]),
                "1",
            )?);
        }
        for reader in &mut readers {
            reader.wait_bytes(b"[out] before\n")?;
        }
        recording.stderr().write_all(b"late-\xff\0\n")?;
        for reader in &mut readers {
            reader.wait_bytes(b"[err] late-\xff\0\n")?;
        }
        assert_eq!(
            fixture
                .log()
                .get(id.clone())
                .map_err(io::Error::other)?
                .status
                .as_bytes(),
            b"running"
        );
        recording.stdout().write_all(b"final partial")?;
        recording.finish(None).map_err(io::Error::other)?;
        let outputs: Vec<Output> = readers
            .into_iter()
            .map(Reader::collect)
            .collect::<io::Result<_>>()?;
        same(&outputs[0], &outputs[1]);
        assert!(outputs[0].status.success());
        assert!(outputs[0].stderr.is_empty());
        assert!(contains(&outputs[0].stdout, b"[out] final partial\n"));
        assert!(contains(&outputs[0].stdout, b"final_status: succeeded\n"));
        fixture.no_fallback()?;
    }
    Ok(())
}

#[test]
fn terminating_a_follower_preserves_the_live_recording_and_reaps_the_reader() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let recording = fixture.start("portable follower termination")?;
    recording.stdout().write_all(b"ready\n")?;
    let id = recording.id().text();
    let mut outputs = Vec::new();
    for native in [false, true] {
        let mut reader = fixture.spawn(native, &args(&["task", "log", &id, "--follow"]), "1")?;
        reader.wait_bytes(b"[out] ready\n")?;
        outputs.push(reader.terminate()?);
        assert_eq!(
            fixture
                .log()
                .get(id.clone())
                .map_err(io::Error::other)?
                .status
                .as_bytes(),
            b"running"
        );
    }
    same(&outputs[0], &outputs[1]);
    assert!(!outputs[0].status.success());
    assert!(!contains(&outputs[0].stdout, b"final_status:"));
    fixture.no_fallback()?;
    assert!(
        fixture
            .compare(&args(&["task", "log", &id]), "1")?
            .status
            .success()
    );
    recording.finish(None).map_err(io::Error::other)?;
    fixture.no_fallback()
}
