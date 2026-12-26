#![cfg(unix)]

#[path = "support/native.rs"]
mod native_support;

use history_rs::history::{self, Run, StartOptions, Time};
#[path = "support/history_tzif.rs"]
mod tzif;
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStringExt,
        io::AsRawFd,
        process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Fixture {
    root: tempfile::TempDir,
    store: PathBuf,
    home: PathBuf,
    fallback: PathBuf,
}
impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::Builder::new()
            .prefix("history-cli-process-")
            .tempdir()?;
        let home = root.path().join("home");
        fs::create_dir(&home)?;
        fs::write(home.join(".cronrc"), "# boundary\n")?;
        Ok(Self {
            store: root.path().join("allowed.json"),
            home,
            fallback: root.path().join("fallback"),
            root,
        })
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
        cmd.args([OsStr::new("--store"), self.store.as_os_str()])
            .args(args)
            .env("HOME", &self.home)
            .env("AGENT", agent)
            .env("TZ", "UTC")
            .env_remove("RUST_ANYTHING_UNIT_HISTORY")
            .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
            .current_dir(&self.home)
            .stdin(Stdio::null())
            .process_group(0);
        native_support::forbid_fallback(&mut cmd, &self.fallback);
        cmd
    }
    fn compare(&self, args: &[&OsStr], agent: &str) -> io::Result<Output> {
        self.compare_tz(args, agent, Some(OsStr::new("UTC")))
    }
    fn compare_tz(&self, args: &[&OsStr], agent: &str, tz: Option<&OsStr>) -> io::Result<Output> {
        fs::write(&self.fallback, "")?;
        let mut results = Vec::new();
        for native in [false, true] {
            let mut cmd = self.command(native, args, agent);
            if let Some(tz) = tz {
                cmd.env("TZ", tz);
            } else {
                cmd.env_remove("TZ");
            }
            results.push(cmd.output()?);
        }
        assert_eq!(results[0].status, results[1].status, "{args:?}");
        assert_eq!(results[0].stdout, results[1].stdout, "{args:?}, TZ={tz:?}");
        assert_eq!(results[0].stderr, results[1].stderr, "{args:?}");
        assert!(
            native_support::receipt_is_empty(&self.fallback)?,
            "native command fell back: {args:?}"
        );
        Ok(results.pop().unwrap())
    }
    fn log(&self) -> history::Log {
        history::new(history::dir_for_store(&self.store))
    }
    fn record(&self, id: &str, status: &str, started: &str, nanos: Option<i64>) -> io::Result<Run> {
        let start = Time::parse(started).map_err(io::Error::other)?;
        let run = Run {
            id: id.into(),
            task_id: "task".into(),
            dir: self.home.as_os_str().as_encoded_bytes().to_vec().into(),
            command: "echo '\\% ñ'\nnext\r\t".into(),
            status: status.into(),
            trigger: "manual".into(),
            started_at: start.clone(),
            finished_at: nanos.map(|n| start.add_nanos(n)).unwrap_or_default(),
            exit_code: if status == "failed" { Some(3) } else { None },
            ..Run::default()
        };
        // Reading metadata accepts offsets that Go's JSON marshaler refuses to
        // write. Persist the original input directly for those read-side probes.
        let mut wire = run.clone();
        wire.started_at = Time::default();
        wire.finished_at = Time::default();
        let mut value: serde_json::Value =
            serde_json::from_slice(&wire.json().map_err(io::Error::other)?)?;
        value["started_at"] = started.into();
        if nanos.is_some() {
            value["finished_at"] = run.finished_at.format().into();
        }
        let path = self.log().output_path(&run);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            path.parent().unwrap().join("meta.json"),
            serde_json::to_vec(&value)?,
        )?;
        let path = self.log().output_path(&run);
        fs::write(
            path.parent().unwrap().parent().unwrap().join("task.json"),
            serde_json::to_vec(&serde_json::json!({"dir":self.home}))?,
        )?;
        fs::write(&path, b"[out] first\n[err] raw-\xff\r\n[out] last")?;
        Ok(run)
    }
    fn save(&self, run: &Run) -> io::Result<()> {
        let output = self.log().output_path(run);
        fs::create_dir_all(output.parent().unwrap())?;
        fs::write(
            output.parent().unwrap().join("meta.json"),
            run.json().map_err(io::Error::other)?,
        )
    }
}
fn args<'a>(values: &[&'a str]) -> Vec<&'a OsStr> {
    values.iter().map(|value| OsStr::new(*value)).collect()
}
const ID: &str = "20200101T000000.000000Z-test";

#[test]
fn human_and_agent_history_and_log_preserve_bytes_flags_and_filters() -> io::Result<()> {
    let f = Fixture::new()?;
    for mode in ["0", "1", " YES "] {
        f.compare(&args(&["task", "history"]), mode)?;
        let mut run = f.record(
            ID,
            "failed",
            "2020-01-01T01:02:03.123456789+05:30",
            Some(3_456_789_123),
        )?;
        run.error = format!("task failed in {}", f.home.display()).into();
        run.warnings = vec![
            format!("warning in {}", f.home.display()).into(),
            "next warning\nline".into(),
        ];
        run.truncated = true;
        f.save(&run)?;
        f.record(
            "20200102T000000.000000Z-test",
            "succeeded",
            "2020-01-02T00:00:00Z",
            Some(0),
        )?;
        f.record(
            "20200103T000000.000000Z-test",
            "running",
            "2020-01-03T00:00:00Z",
            None,
        )?;
        for values in [
            vec!["task", "history"],
            vec!["task", "history", "--limit=0"],
            vec!["task", "history", "--limit", "1", "--limit", "2"],
            vec!["task", "history", "--task=task"],
            vec!["task", "history", "--task=absent"],
            vec!["task", "history", "."],
            vec!["task", "history", "../missing"],
            vec!["task", "log", ID],
            vec!["task", "log", ID, "--tail=1"],
            vec!["task", "log", "--tail", "2", ID],
            vec!["task", "log", ID, "--tail=1", "--tail=0", "--follow=false"],
            vec!["task", "log", ID, "-f=false"],
            vec!["task", "log", ID, "--follow"],
        ] {
            f.compare(&args(&values), mode)?;
        }
        for id in [
            ID,
            "20200102T000000.000000Z-test",
            "20200103T000000.000000Z-test",
        ] {
            fs::remove_dir_all(
                f.log()
                    .output_path(&Run {
                        id: id.into(),
                        task_id: "task".into(),
                        ..Run::default()
                    })
                    .parent()
                    .unwrap(),
            )?;
        }
    }
    Ok(())
}

#[test]
fn custom_tzif_local_zone_preserves_original_acceptance() -> io::Result<()> {
    let f = Fixture::new()?;
    f.record(ID, "succeeded", "2020-01-01T00:00:00Z", Some(1))?;
    for indicators in [0_u32, 1, 2] {
        let mut data = b"TZif\0".to_vec();
        data.extend_from_slice(&[0; 15]);
        for count in [indicators, 0, 0, 0, 1, 4] {
            data.extend_from_slice(&count.to_be_bytes());
        }
        data.extend_from_slice(&3600_i32.to_be_bytes());
        data.extend_from_slice(b"\0\0ONE\0");
        data.extend(std::iter::repeat_n(0, indicators as usize));
        let path = f.root.path().join(format!("zone-{indicators}"));
        fs::write(&path, data)?;
        f.compare_tz(&args(&["task", "history"]), "0", Some(path.as_os_str()))?;
    }
    Ok(())
}

#[test]
fn decoder_edge_cases_reach_history_and_log_without_changing_persisted_bytes() -> io::Result<()> {
    let f = Fixture::new()?;
    let mut paths = Vec::new();
    for (i, date) in tzif::dates().into_iter().enumerate() {
        let id = format!("20200101T000000.{i:06}Z-zone-fixture");
        let run = f.record(&id, "blocked", date, None)?;
        let path = f
            .log()
            .output_path(&run)
            .parent()
            .unwrap()
            .join("meta.json");
        paths.push((id, path.clone(), fs::read(path)?));
    }
    // Decoder comparisons exhaust the byte fixtures separately. These selected
    // cases carry raw labels, extreme offsets, transition selection and footer
    // acceptance through the actual CLI, including its agent-mode invariance.
    for (index, (label, bytes)) in tzif::cases().into_iter().enumerate() {
        if index % 7 != 0 && !label.contains("first") && !label.contains("header") {
            continue;
        }
        let zone = f.root.path().join("local-zone");
        fs::write(&zone, bytes)?;
        for mode in ["0", "1"] {
            f.compare_tz(
                &args(&["task", "history", "--limit=0"]),
                mode,
                Some(zone.as_os_str()),
            )?;
            f.compare_tz(
                &args(&["task", "log", &paths[0].0]),
                mode,
                Some(zone.as_os_str()),
            )?;
        }
    }
    let archive_dir = f.root.path().join("lib/time");
    fs::create_dir_all(&archive_dir)?;
    let zone_name = "cron-person-fixture/history";
    fs::write(
        archive_dir.join("zoneinfo.zip"),
        tzif::zip(zone_name.as_bytes(), &tzif::fixed(3601, b"ZIP\0", 2), 0),
    )?;
    for mode in ["0", "1"] {
        for argv in [
            vec!["task", "history", "--limit=0"],
            vec!["task", "log", &paths[0].0],
        ] {
            let expected = f
                .command(false, &args(&argv), mode)
                .env("GOROOT", f.root.path())
                .env("TZ", zone_name)
                .output()?;
            let actual = f
                .command(true, &args(&argv), mode)
                .env("GOROOT", f.root.path())
                .env("TZ", zone_name)
                .output()?;
            assert_eq!(actual.status, expected.status);
            assert_eq!(actual.stdout, expected.stdout);
            assert_eq!(actual.stderr, expected.stderr);
            assert!(native_support::receipt_is_empty(&f.fallback)?);
        }
    }
    for (_, path, before) in paths {
        assert_eq!(fs::read(path)?, before);
    }
    Ok(())
}

#[test]
fn historical_local_zones_offsets_and_saturating_signed_durations_match_go() -> io::Result<()> {
    let f = Fixture::new()?;
    for date in [
        "0000-01-01T00:00:00Z",
        "0001-01-01T00:00:00Z",
        "1800-01-01T00:00:00+01:00",
        "1900-07-01T00:00:00-07:52",
        "2024-07-01T12:34:56.123456789+05:30",
        "9999-12-31T23:59:59-24:60",
    ] {
        f.record(ID, "blocked", date, None)?;
        for tz in [
            None,
            Some(""),
            Some("UTC"),
            Some("America/New_York"),
            Some(":Asia/Kathmandu"),
            Some("FOO3"),
            Some("/usr/share/zoneinfo/Europe/Paris"),
            Some("../UTC"),
            Some("invalid-zone"),
        ] {
            for mode in ["0", "1"] {
                f.compare_tz(&args(&["task", "history"]), mode, tz.map(OsStr::new))?;
                f.compare_tz(&args(&["task", "log", ID]), mode, tz.map(OsStr::new))?;
            }
        }
    }
    for nanos in [
        0,
        499_999,
        500_000,
        -500_000,
        1_234_567,
        -1_234_567,
        1_000_000_000,
        65_123_456_789,
        3_600_000_000_000,
        i64::MIN,
        i64::MAX,
    ] {
        f.record(ID, "failed", "2020-01-01T00:00:00Z", Some(nanos))?;
        for mode in ["0", "1"] {
            f.compare(&args(&["task", "history"]), mode)?;
            f.compare(&args(&["task", "log", ID]), mode)?;
        }
    }
    Ok(())
}

#[test]
fn empty_missing_malformed_and_output_failures_match_go() -> io::Result<()> {
    let mut f = Fixture::new()?;
    for mode in ["0", "1"] {
        for values in [
            vec!["task", "history", "--limit=-1"],
            vec!["task", "log", "missing"],
            vec!["task", "log", "missing", "--tail=-1"],
        ] {
            f.compare(&args(&values), mode)?;
        }
    }
    let run = f.record(ID, "succeeded", "2020-01-01T00:00:00Z", Some(1))?;
    let output = f.log().output_path(&run);
    for contents in [b"".as_slice(), b"[out] a\n", &[b'x'; 65545]] {
        fs::write(&output, contents)?;
        for mode in ["0", "1"] {
            for tail in ["0", "1"] {
                f.compare(&args(&["task", "log", ID, "--tail", tail]), mode)?;
            }
        }
    }
    fs::remove_file(&output)?;
    for mode in ["0", "1"] {
        for follow in ["--follow=false", "--follow=true"] {
            f.compare(&args(&["task", "log", ID, follow]), mode)?;
        }
    }
    fs::create_dir(&output)?;
    f.compare(&args(&["task", "log", ID]), "1")?;
    let meta = output.parent().unwrap().join("meta.json");
    for content in [
        b"{".as_slice(),
        b"{\"started_at\":\"bad\"}",
        b"{\"warnings\":42}",
        b"{\"dir\":\"bad-\xff\",\"command\":\"raw-\xfe\"}",
    ] {
        fs::write(&meta, content)?;
        for mode in ["0", "1"] {
            f.compare(&args(&["task", "history"]), mode)?;
            f.compare(&args(&["task", "log", ID]), mode)?;
        }
    }
    fs::remove_file(&meta)?;
    f.compare(&args(&["task", "history"]), "0")?;
    f.compare(&args(&["task", "log", ID]), "1")?;
    // Filesystem diagnostics retain non-UTF-8 paths even though JSON replaces invalid string bytes.
    let store = f
        .root
        .path()
        .join(OsString::from_vec(b"raw-\xff/allowed.json".to_vec()));
    match fs::create_dir_all(store.parent().unwrap()) {
        Ok(()) => {
            f.store = store;
            fs::write(f.store.parent().unwrap().join("runs"), "not a directory")?;
            for mode in ["0", "1"] {
                f.compare(&args(&["task", "history"]), mode)?;
            }
        }
        Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
            eprintln!("host rejected raw history directory fixture: {error}");
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

#[test]
fn store_failures_and_removed_working_directory_preserve_error_order() -> io::Result<()> {
    let f = Fixture::new()?;
    fs::create_dir(&f.store)?;
    for mode in ["0", "1"] {
        f.compare(&args(&["task", "history", "--limit=-1"]), mode)?;
        f.compare(&args(&["task", "log", "missing", "--tail=-1"]), mode)?;
    }
    fs::remove_dir(&f.store)?;
    let mut results = Vec::new();
    for native in [false, true] {
        let cwd = f.root.path().join(format!("removed-{native}"));
        fs::create_dir(&cwd)?;
        let cwd_c = std::ffi::CString::new(cwd.as_os_str().as_encoded_bytes())?;
        let mut command = f.command(native, &args(&["task", "history", "."]), "1");
        command.current_dir(&cwd);
        // SAFETY: the child removes its now-empty cwd using an owned C string;
        // rmdir is async-signal-safe and no parent state changes.
        unsafe {
            command.pre_exec(move || {
                if libc::rmdir(cwd_c.as_ptr()) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        results.push(command.output()?);
    }
    assert_eq!(results[0].status, results[1].status);
    assert_eq!(results[0].stdout, results[1].stdout);
    assert_eq!(results[0].stderr, results[1].stderr);
    assert!(native_support::receipt_is_empty(&f.fallback)?);
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn standard_output_errors_and_sigpipe_preserve_original_status() -> io::Result<()> {
    let f = Fixture::new()?;
    f.record(ID, "succeeded", "2020-01-01T00:00:00Z", Some(1))?;
    for mode in ["0", "1"] {
        for values in [
            vec!["task", "history"],
            vec!["task", "log", ID],
            vec!["task", "log", ID, "--follow"],
        ] {
            let mut outputs = Vec::new();
            for native in [false, true] {
                outputs.push(
                    f.command(native, &args(&values), mode)
                        .stdout(fs::OpenOptions::new().write(true).open("/dev/full")?)
                        .output()?,
                );
                let (reader, writer) = io::pipe()?;
                drop(reader);
                let result = f
                    .command(native, &args(&values), mode)
                    .stdout(writer)
                    .output()?;
                assert_eq!(result.status.signal(), Some(libc::SIGPIPE));
            }
            assert_eq!(outputs[0].status, outputs[1].status);
            assert_eq!(outputs[0].stderr, outputs[1].stderr);
        }
    }
    Ok(())
}

#[test]
fn default_limit_and_raw_filter_and_identifier_bytes_remain_native() -> io::Result<()> {
    let f = Fixture::new()?;
    for n in 0..25 {
        f.record(
            &format!("20200101T000000.{n:06}Z-test"),
            "succeeded",
            "2020-01-01T00:00:00Z",
            Some(1),
        )?;
    }
    let result = f.compare(&args(&["task", "history"]), "1")?;
    assert_eq!(result.stdout.iter().filter(|b| **b == b'\n').count(), 40);
    f.compare(&args(&["task", "history", "--limit=0"]), "1")?;
    let raw = OsString::from_vec(b"raw-\xff".to_vec());
    f.compare(
        &[
            OsStr::new("task"),
            OsStr::new("history"),
            OsStr::new("--task"),
            &raw,
        ],
        "1",
    )?;
    f.compare(&[OsStr::new("task"), OsStr::new("log"), &raw], "0")?;
    f.compare(&[OsStr::new("task"), OsStr::new("history"), &raw], "1")?;
    for values in [
        vec!["task", "history", "--store", f.store.to_str().unwrap()],
        vec!["task", "log", ID, "--config", "/invalid/config"],
    ] {
        f.compare(&args(&values), "1")?;
    }
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn follow_reports_actual_late_stdout_write_failure() -> io::Result<()> {
    check_follow_file_limit(false)
}

#[test]
#[cfg(target_os = "linux")]
fn follow_append_stdout_preserves_generic_copy_failure() -> io::Result<()> {
    check_follow_file_limit(true)
}

#[cfg(target_os = "linux")]
fn check_follow_file_limit(append: bool) -> io::Result<()> {
    let f = Fixture::new()?;
    let recording = f
        .log()
        .start(StartOptions {
            dir: f.home.as_os_str().as_encoded_bytes().to_vec().into(),
            command: "late failure".into(),
            ..StartOptions::default()
        })
        .map_err(io::Error::other)?;
    let id = recording.id().text();
    recording.stdout().write_all(b"ready\n")?;
    let mut children = Vec::new();
    for native in [false, true] {
        let output = f.root.path().join(format!("limit-output-{native}"));
        let errors = f.root.path().join(format!("limit-errors-{native}"));
        let mut command = f.command(native, &args(&["task", "log", &id, "--follow"]), "1");
        // A coverage profile is also a regular file. Keep profiler shutdown
        // outside this probe's deliberate process-wide file-size limit.
        command.env("LLVM_PROFILE_FILE", "/dev/null");
        // SAFETY: pre_exec calls only async-signal-safe libc functions, using
        // stack-owned values, before the forked child starts either CLI.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                let limit = libc::rlimit {
                    rlim_cur: 4096,
                    rlim_max: 4096,
                };
                if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = Process(
            command
                .stdout(
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .append(append)
                        .open(&output)?,
                )
                .stderr(fs::File::create(&errors)?)
                .spawn()?,
        );
        children.push((child, output, errors));
    }
    for (_, path, _) in &children {
        wait_bytes(path, b"[out] ready\n")?;
    }
    recording.stdout().write_all(&[b'x'; 8192])?;
    recording.stdout().write_all(b"\n")?;
    for (child, _, _) in &mut children {
        assert_eq!(child.wait()?.code(), Some(1));
    }
    assert_eq!(fs::read(&children[0].1)?, fs::read(&children[1].1)?);
    assert_eq!(fs::read(&children[0].2)?, fs::read(&children[1].2)?);
    let errors = fs::read(&children[0].2)?;
    assert_eq!(
        errors
            .windows(b"copy_file_range:".len())
            .any(|w| w == b"copy_file_range:"),
        !append
    );
    recording.finish(None).map_err(io::Error::other)?;
    Ok(())
}

#[test]
fn follow_late_closed_stdout_preserves_sigpipe() -> io::Result<()> {
    let f = Fixture::new()?;
    let recording = f
        .log()
        .start(StartOptions {
            dir: f.home.as_os_str().as_encoded_bytes().to_vec().into(),
            command: "late pipe failure".into(),
            ..StartOptions::default()
        })
        .map_err(io::Error::other)?;
    recording.stdout().write_all(b"ready\n")?;
    for native in [false, true] {
        let stderr_path = f.root.path().join(format!("late-pipe-{native}.stderr"));
        let mut child = Process(
            f.command(
                native,
                &args(&["task", "log", &recording.id().text(), "--follow"]),
                "1",
            )
            .stdout(Stdio::piped())
            .stderr(fs::File::create(&stderr_path)?)
            .spawn()?,
        );
        let mut reader = child
            .0
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("stdout pipe missing"))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut output = Vec::new();
        while !output
            .windows(b"[out] ready\n".len())
            .any(|w| w == b"[out] ready\n")
        {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "initial follow output missing",
                ));
            }
            let mut descriptor = libc::pollfd {
                fd: reader.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: poll borrows one initialized entry and its live pipe fd.
            let ready = unsafe { libc::poll(&mut descriptor, 1, 100) };
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if ready > 0 {
                let mut bytes = [0; 1024];
                let count = reader.read(&mut bytes)?;
                if count == 0 {
                    return Err(io::Error::other("follower closed before initial output"));
                }
                output.extend_from_slice(&bytes[..count]);
            }
        }
        drop(reader);
        // A process that another test is spawning can hold a copy of the pipe for a moment
        // and accept one late line, so keep writing until the follower meets a closed pipe.
        let status = child.wait_while(|| recording.stdout().write_all(b"after pipe closed\n")).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "{error}; native={native}, pid={}, status={:?}, initial={output:?}, stderr={:?}",
                    child.0.id(),
                    child.0.try_wait(),
                    fs::read(&stderr_path)
                ),
            )
        })?;
        assert_eq!(
            status.signal(),
            Some(libc::SIGPIPE),
            "native={native}, initial={output:?}, stderr={:?}",
            fs::read(&stderr_path)?
        );
    }
    recording.finish(None).map_err(io::Error::other)
}

// Every actual child is owned, bounded, and reaped even on an assertion failure.
struct Process(Child);
impl Process {
    fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        self.wait_while(|| Ok(()))
    }
    fn wait_while(
        &mut self,
        mut act: impl FnMut() -> io::Result<()>,
    ) -> io::Result<std::process::ExitStatus> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "follower did not exit",
                ));
            }
            act()?;
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn signal(&self, signal: i32) -> io::Result<()> {
        // SAFETY: kill addresses the process group explicitly created for this child.
        if unsafe { libc::kill(-(self.0.id() as i32), signal) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.signal(libc::SIGTERM);
            if self.wait().is_err() {
                let _ = self.signal(libc::SIGKILL);
            }
        }
        let _ = self.0.wait();
    }
}
fn wait_bytes(path: &Path, needle: &[u8]) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if fs::read(path)?.windows(needle.len()).any(|p| p == needle) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("missing streamed bytes in {}", path.display()),
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn actual_live_follow_streams_appends_and_completion_and_reaps_both_clis() -> io::Result<()> {
    let f = Fixture::new()?;
    for mode in ["0", "1"] {
        for tail in ["0", "1"] {
            let recording = f
                .log()
                .start(StartOptions {
                    dir: f.home.as_os_str().as_encoded_bytes().to_vec().into(),
                    command: "live".into(),
                    trigger: "manual".into(),
                    ..StartOptions::default()
                })
                .map_err(io::Error::other)?;
            recording.stdout().write_all(b"early\n")?;
            let id = recording.id().text();
            let mut children = Vec::new();
            for native in [false, true] {
                let output = f.root.path().join(format!("stream-{native}"));
                let errors = f.root.path().join(format!("errors-{native}"));
                let child = f
                    .command(
                        native,
                        &args(&["task", "log", &id, "--follow", "--tail", tail]),
                        mode,
                    )
                    .stdout(fs::File::create(&output)?)
                    .stderr(fs::File::create(&errors)?)
                    .spawn()?;
                children.push((Process(child), output, errors));
            }
            for (_, output, _) in &children {
                wait_bytes(output, b"[out] early\n")?;
            }
            recording.stderr().write_all(b"late\n")?;
            for (_, output, _) in &children {
                wait_bytes(output, b"[err] late\n")?;
            }
            recording.finish(None).map_err(io::Error::other)?;
            for (child, _, errors) in &mut children {
                assert!(child.wait()?.success());
                assert!(fs::read(errors)?.is_empty());
            }
            assert_eq!(fs::read(&children[0].1)?, fs::read(&children[1].1)?);
            assert!(native_support::receipt_is_empty(&f.fallback)?);
        }
    }
    Ok(())
}

#[test]
fn follow_cancellation_terminates_only_follower_and_preserves_live_recorder() -> io::Result<()> {
    let f = Fixture::new()?;
    let recording = f
        .log()
        .start(StartOptions {
            dir: f.home.as_os_str().as_encoded_bytes().to_vec().into(),
            command: "cancel".into(),
            trigger: "cron".into(),
            ..StartOptions::default()
        })
        .map_err(io::Error::other)?;
    let id = recording.id().text();
    recording.stdout().write_all(b"ready\n")?;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        for native in [false, true] {
            let path = f.root.path().join("cancel-output");
            let mut process = Process(
                f.command(native, &args(&["task", "log", &id, "-f"]), "1")
                    .stdout(fs::File::create(&path)?)
                    .stderr(Stdio::null())
                    .spawn()?,
            );
            wait_bytes(&path, b"[out] ready\n")?;
            process.signal(signal)?;
            assert_eq!(process.wait()?.signal(), Some(signal));
            assert!(!fs::read(&path)?.windows(13).any(|p| p == b"final_status:"));
            assert_eq!(
                f.log()
                    .get(id.clone())
                    .map_err(io::Error::other)?
                    .status
                    .as_bytes(),
                b"running"
            );
        }
    }
    recording.finish(None).map_err(io::Error::other)?;
    Ok(())
}

#[test]
fn metadata_errors_operational_flags_and_native_selection_are_explicit() -> io::Result<()> {
    let f = Fixture::new()?;
    for (values, native) in [
        (vec!["task", "history", "--help"], true),
        (vec!["task", "log", "--help"], true),
        (vec!["task", "history", "extra", "extra"], true),
        (vec!["task", "log"], true),
        (vec!["task", "history", "--limit=invalid"], true),
        (vec!["task", "history", "--limit=010"], true),
        (vec!["task", "log", ID, "--tail=010"], true),
        (vec!["task", "log", ID, "--follow=1"], true),
        (vec!["task", "--limit=1", "history"], true),
        (vec!["task", "--tail=1", "log", ID], true),
        (vec!["task", "--help", "history"], true),
        (vec!["task", "log", ID, "--follow=invalid"], true),
        (vec!["task", "history", "--unknown"], true),
        (vec!["task", "log", ID, "--unknown"], true),
    ] {
        fs::write(&f.fallback, "")?;
        let expected = f.command(false, &args(&values), "1").output()?;
        let actual = f.command(true, &args(&values), "1").output()?;
        assert_eq!(expected.status, actual.status);
        assert_eq!(expected.stdout, actual.stdout);
        assert_eq!(expected.stderr, actual.stderr);
        assert_eq!(
            native_support::receipt_is_empty(&f.fallback)?,
            native,
            "{values:?}"
        );
    }
    for values in [vec!["task", "history"], vec!["task", "log", ID]] {
        fs::write(&f.fallback, "")?;
        let expected = f.command(false, &args(&values), "1").output()?;
        let actual = f.command(true, &args(&values), "1").output()?;
        assert_eq!(expected.status, actual.status);
        assert_eq!(expected.stdout, actual.stdout);
        assert_eq!(expected.stderr, actual.stderr);
        assert!(native_support::receipt_is_empty(&f.fallback)?);
    }
    Ok(())
}
