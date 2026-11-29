#![cfg(unix)]
#[path = "../../reference/path-fixture.rs"]
mod path_fixture;
use history_rs::history::{Filter, Log};
use runner_rs::runner::{Cause, Context, ExecOptions, Runner};
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context as TaskContext, Poll},
    time::Duration,
};
use store_rs::store::Store;
use tokio::io::{AsyncRead, ReadBuf};

fn fixture(content: &[u8]) -> (tempfile::TempDir, Store, Log) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(".cronrc"), content).unwrap();
    let store = Store::new(root.path().join("allowed.json")).unwrap();
    store.allow(root.path()).unwrap();
    let log = Log::new(root.path().join("runs"));
    (root, store, log)
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn live_recording_has_lock_and_callback_precedes_execution() {
    let (root, store, log) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let output = Arc::new(Mutex::new(Vec::new()));
    let mut callback = |id: &history_rs::history::GoString| {
        let run = log.list(&Filter::default()).unwrap().pop().unwrap();
        assert_eq!(run.id, *id);
        assert_eq!(run.status.text(), "running");
        assert!(!root.path().join("executed").exists());
    };
    let mut opts = ExecOptions::new(root.path(), "printf done; touch executed");
    opts.history = Some(&log);
    opts.stdout = Some(output.clone());
    opts.stderr = Some(output.clone());
    opts.on_start = Some(&mut callback);
    opts.warnings.push("initial warning".into());
    opts.grace = Duration::ZERO;
    runtime()
        .block_on(Runner::new(&store).exec(&Context::default(), opts))
        .unwrap();
    let run = log.list(&Filter::default()).unwrap().pop().unwrap();
    assert_eq!(run.status.text(), "succeeded");
    assert_eq!(run.warnings[0].text(), "initial warning");
    assert_eq!(&*output.lock().unwrap(), b"done");
    assert!(root.path().join("executed").exists());
}

#[test]
fn cancellation_is_typed_and_recorded_after_group_shutdown() {
    let (root, store, log) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let context = Context::default();
    let mut opts = ExecOptions::new(
        root.path(),
        "trap '' TERM; printf ready; while :; do :; done",
    );
    let output = Arc::new(Mutex::new(Vec::new()));
    opts.stdout = Some(output.clone());
    opts.stderr = Some(output.clone());
    opts.history = Some(&log);
    opts.grace = Duration::from_millis(20);
    runtime().block_on(async {
        let runner = Runner::new(&store);
        let execution = runner.exec(&context, opts);
        let cancel = async {
            while output.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            context.cancel();
        };
        let (result, ()) = tokio::join!(execution, cancel);
        let error = result.unwrap_err();
        assert!(matches!(error.causes[0], Cause::Signal(libc::SIGKILL)));
        assert_eq!(error.exit_code(), Some(-1));
        assert!(!error.is_cancelled());
        assert!(error.to_string().contains("signal: killed"));
    });
    assert_eq!(
        log.list(&Filter::default()).unwrap()[0].status.text(),
        "failed"
    );
}

#[test]
fn asynchronous_input_cannot_hang_wait() {
    struct Pending;
    impl AsyncRead for Pending {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut TaskContext<'_>,
            _: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }
    let (root, store, log) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let mut input = Pending;
    let output = Arc::new(Mutex::new(Vec::new()));
    let context = Context::default();
    let mut opts = ExecOptions::new(root.path(), "printf ready");
    opts.stdin = Some(&mut input);
    opts.stdout = Some(output.clone());
    opts.stderr = Some(output.clone());
    opts.history = Some(&log);
    opts.grace = Duration::from_millis(20);
    runtime()
        .block_on(Runner::new(&store).exec(&context, opts))
        .unwrap();
    let run = log.list(&Filter::default()).unwrap().pop().unwrap();
    assert_eq!(run.warnings.len(), 1);
}

#[test]
fn input_and_output_failures_remain_io_errors() {
    struct Broken;
    impl AsyncRead for Broken {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut TaskContext<'_>,
            _: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Poll::Ready(Err(io::Error::other("input failed")))
        }
    }
    impl io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("output failed"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let (root, store, _) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    for output_broken in [false, true] {
        let mut input = Broken;
        let mut opts = ExecOptions::new(
            root.path(),
            if output_broken {
                "printf output"
            } else {
                "cat"
            },
        );
        if output_broken {
            opts.stdout = Some(Arc::new(Mutex::new(Broken)));
        } else {
            opts.stdin = Some(&mut input);
        }
        let error = runtime()
            .block_on(Runner::new(&store).exec(&Context::default(), opts))
            .unwrap_err();
        assert!(error.to_string().contains(if output_broken {
            "output failed"
        } else {
            "input failed"
        }));
        assert!(error.causes.iter().all(|e| matches!(e, Cause::Io(_))));
        assert!(std::error::Error::source(&error).is_some());
    }
}

#[test]
fn child_exit_wins_over_closed_stdin_and_caller_output_errors() {
    let (root, store, _) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let data = vec![b'x'; 1 << 20];
    for code in [0, 7] {
        let mut input = data.as_slice();
        let mut opts = ExecOptions::new(root.path(), format!("exit {code}"));
        opts.stdin = Some(&mut input);
        let result = runtime().block_on(Runner::new(&store).exec(&Context::default(), opts));
        if code == 0 {
            result.unwrap();
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.causes.len(), 1);
            assert_eq!(error.exit_code(), Some(7));
        }
    }
}

#[test]
fn cancellation_with_successful_trap_is_context_error() {
    let (root, store, _) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let context = Context::default();
    let output = Arc::new(Mutex::new(Vec::new()));
    let mut opts = ExecOptions::new(
        root.path(),
        "trap 'exit 0' TERM; printf ready; while :; do :; done",
    );
    opts.stdout = Some(output.clone());
    opts.grace = Duration::from_millis(100);
    runtime().block_on(async {
        let runner = Runner::new(&store);
        let cancel = async {
            while output.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            context.cancel();
        };
        let (result, ()) = tokio::join!(runner.exec(&context, opts), cancel);
        let error = result.unwrap_err();
        assert!(error.is_cancelled());
        assert_eq!(error.exit_code(), None);
    });
}

#[test]
fn dropping_execution_future_kills_and_reaps_the_leader() {
    let (root, store, log) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    runtime().block_on(async {
        let context = Context::default();
        let runner = Runner::new(&store);
        let mut opts = ExecOptions::new(root.path(), "echo $$ > leader; while :; do :; done");
        opts.history = Some(&log);
        let pid = {
            let execution = runner.exec(&context, opts);
            tokio::pin!(execution);
            tokio::select! {
                r=&mut execution=>panic!("unexpected exit: {r:?}"),
                pid=tokio::time::timeout(Duration::from_secs(3), async {
                    loop {
                        match std::fs::read_to_string(root.path().join("leader")) {
                            Ok(text) if text.ends_with('\n') => {
                                let pid: i32 = text.trim().parse().expect("complete leader PID");
                                assert!(pid > 0);
                                break pid;
                            }
                            Ok(_) => (),
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                            Err(error) => panic!("reading leader PID: {error}"),
                        }
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                }) => pid.expect("leader must publish its complete PID before cancellation"),
            }
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                // SAFETY: signal zero observes the owned process without signaling it.
                let gone = unsafe { libc::kill(pid, 0) } == -1;
                if gone {
                    assert_eq!(
                        std::io::Error::last_os_error().raw_os_error(),
                        Some(libc::ESRCH)
                    );
                }
                if gone && log.list(&Filter::default()).unwrap()[0].status.text() == "interrupted" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            log.list(&Filter::default()).unwrap()[0].status.text(),
            "interrupted"
        );
    });
}

#[test]
fn raw_paths_are_not_lossily_reencoded() {
    let (root, store, _) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    let dir = path_fixture::create(root.path(), b"bad\nraw\xff", |path| {
        std::fs::create_dir(path)
    });
    let name = dir.file_name().unwrap().as_encoded_bytes();
    let opts = ExecOptions::new(&dir, "true");
    let error = runtime()
        .block_on(Runner::new(&store).exec(&Context::default(), opts))
        .unwrap_err();
    assert!(error.error_bytes().windows(name.len()).any(|b| b == name));
    assert!(error.to_string().contains("no .cronrc file found"));
}

#[test]
fn history_failure_does_not_hide_task_completion_or_its_typed_source() {
    let (root, store, log) = fixture(b"SHELL=/bin/sh\n@daily true\n");
    std::fs::write(log.root(), b"not a directory").unwrap();
    let opts = {
        let mut o = ExecOptions::new(root.path(), "touch completed");
        o.history = Some(&log);
        o
    };
    let error = runtime()
        .block_on(Runner::new(&store).exec(&Context::default(), opts))
        .unwrap_err();
    assert!(root.path().join("completed").exists());
    assert!(matches!(error.causes[0], Cause::History(_)));
    assert!(std::error::Error::source(&error).is_some());
    std::fs::write(root.path().join("allowed.json"), b"{").unwrap();
    let error = runtime()
        .block_on(
            Runner::new(&store).exec(&Context::default(), ExecOptions::new(root.path(), "false")),
        )
        .unwrap_err();
    assert!(matches!(error.causes[0], Cause::Store(_)));
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(feature = "bridge")]
#[test]
fn unavailable_adapter_fixture_is_an_error_instead_of_a_panic() {
    let root = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_runner-probe"))
        .arg("{}")
        .env("TMPDIR", root.path().join("missing"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .contains("No such file or directory")
    );
}

#[cfg(all(feature = "bridge", target_os = "linux"))]
#[test]
fn recorded_originals_match_native_runner() {
    let mut count = 0;
    let known: Vec<serde_json::Value> = include_str!("../known-diffs.jsonl")
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    let mut accepted = 0;
    for row in include_str!("../cases.jsonl").lines() {
        let row: serde_json::Value = serde_json::from_str(row).unwrap();
        let Some(data) = row["args"][0].as_str() else {
            continue;
        };
        let result = runner_rs::port::scenario(data.into());
        let exception = known
            .iter()
            .find(|k| k["fn"] == row["fn"] && k["args"] == row["args"]);
        if let Some(exception) = exception {
            assert_eq!(result.unwrap(), exception["actual"]["ok"].as_str().unwrap());
            accepted += 1;
        } else if let Some(expected) = row["ok"].as_str() {
            assert_eq!(result.unwrap(), expected, "{data}");
        } else {
            assert_eq!(
                result.unwrap_err(),
                row["error"].as_str().unwrap(),
                "{data}"
            );
        }
        count += 1;
    }
    assert_eq!(count, 318);
    assert_eq!(accepted, 3);
}

#[cfg(feature = "bridge")]
#[test]
fn relative_shell_lookup_requires_the_last_explicit_godebug_opt_in()
-> Result<(), Box<dyn std::error::Error>> {
    use std::{
        os::unix::process::CommandExt,
        path::PathBuf,
        process::{Child, Command, Stdio},
        time::Instant,
    };

    struct Probe {
        child: Child,
        task_pid: PathBuf,
        reaped: bool,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            if self.reaped {
                return;
            }
            let mut groups = vec![self.child.id() as i32];
            if let Ok(pid) = std::fs::read_to_string(&self.task_pid)
                && let Ok(pid) = pid.trim().parse::<i32>()
                && pid > 0
            {
                groups.push(pid);
            }
            for signal in [libc::SIGTERM, libc::SIGKILL] {
                for group in &groups {
                    // SAFETY: these are the owned probe group and the task's
                    // separately created group, published by its shell.
                    unsafe { libc::kill(-*group, signal) };
                }
                if signal == libc::SIGTERM {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    let (root, _, log) = fixture(b"SHELL=fixture-shell\n@daily true\n");
    std::os::unix::fs::symlink("/bin/sh", root.path().join("fixture-shell"))?;
    for (index, setting) in [
        None,
        Some("execerrdot=0,execerrdot=1"),
        Some("execerrdot=1,execerrdot=0"),
    ]
    .into_iter()
    .enumerate()
    {
        let stdout = root.path().join(format!("probe-{index}.stdout"));
        let stderr = root.path().join(format!("probe-{index}.stderr"));
        let task_pid = root.path().join(format!("owned-task-{index}.pid"));
        let command = format!("printf '%s' \"$$\" > owned-task-{index}.pid; printf lookup");
        let mut probe = Command::new(env!("CARGO_BIN_EXE_runner-probe"));
        probe
            .arg("native")
            .arg(root.path())
            .arg(&command)
            .arg("100")
            .current_dir(root.path())
            .process_group(0)
            .env("PATH", ".")
            .env_remove("GODEBUG")
            .stdin(Stdio::null())
            .stdout(std::fs::File::create(&stdout)?)
            .stderr(std::fs::File::create(&stderr)?);
        if let Some(setting) = setting {
            probe.env("GODEBUG", setting);
        }
        let mut probe = Probe {
            child: probe.spawn()?,
            task_pid,
            reaped: false,
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = probe.child.try_wait()? {
                probe.reaped = true;
                break status;
            }
            if Instant::now() >= deadline {
                return Err(format!("relative-shell probe timed out: {setting:?}").into());
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(
            status.success(),
            "{setting:?}: {:?}",
            std::fs::read(&stderr)?
        );
        assert_eq!(std::fs::read(&stderr)?, b"", "{setting:?}");
        let answer: serde_json::Value = serde_json::from_slice(&std::fs::read(stdout)?)?;
        assert_eq!(answer["err"], "", "{setting:?}: {answer}");
        let runs = log.list(&Filter::default())?;
        let run = runs
            .iter()
            .find(|run| Some(run.id.text().as_str()) == answer["id"].as_str())
            .ok_or("probe did not publish its actual recording")?;
        let allowed = index == 2;
        assert_eq!(probe.task_pid.exists(), allowed, "{setting:?}: {answer}");
        if allowed {
            assert_eq!(answer["error"], "");
            assert_eq!(
                hex::decode(answer["out"].as_str().ok_or("missing output")?)?,
                b"lookup"
            );
            assert_eq!(run.status.text(), "succeeded");
            assert_eq!(run.exit_code, Some(0));
        } else {
            assert_eq!(answer["out"], "");
            assert!(
                answer["error"]
                    .as_str()
                    .ok_or("missing lookup diagnostic")?
                    .contains("exec: \"fixture-shell\": cannot run executable found relative to current directory"),
                "{setting:?}: {answer}"
            );
            assert_eq!(run.status.text(), "failed");
            assert_eq!(run.exit_code, None);
        }
    }
    root.close()?;
    Ok(())
}
