#[cfg(target_os = "linux")]
#[path = "support/probe_path.rs"]
mod probe_path;
use history_rs::history::*;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::{Duration, Instant},
};

fn start(log: &Log, dir: &str, command: &str) -> Recording {
    log.start(StartOptions {
        dir: dir.into(),
        command: command.into(),
        trigger: TRIGGER_CRON.into(),
        ..StartOptions::default()
    })
    .unwrap()
}
fn finish(log: &Log, dir: &str, command: &str) -> Run {
    let rec = start(log, dir, command);
    rec.finish(None).unwrap();
    log.get(rec.id().clone()).unwrap()
}
fn metadata(root: &Path, task: &str, id: &str, status: &str) {
    let path = root.join(task).join(id);
    fs::create_dir_all(&path).unwrap();
    let run = Run {
        id: id.into(),
        task_id: task.into(),
        dir: "/srv/a".into(),
        command: "one".into(),
        status: status.into(),
        started_at: Time::parse("2020-01-01T00:00:00Z").unwrap(),
        ..Run::default()
    };
    fs::write(path.join("meta.json"), run.json().unwrap()).unwrap();
    fs::write(path.join("output.log"), b"payload\n").unwrap();
}

#[test]
fn identities_and_time() {
    assert_eq!(task_id(b"", b""), "6e340b9cffb3");
    assert_eq!(task_id(b"a\0b", b"c"), task_id(b"a", b"b\0c"));
    assert_eq!(dir_for_store("a/../b/file"), Path::new("b/runs"));
    assert_eq!(dir_for_store(""), Path::new("runs"));
    let zero = Time::default();
    assert!(zero.is_zero());
    assert_eq!(zero.format(), "0001-01-01T00:00:00Z");
    let a = Time::parse("2026-01-02T3:04:05,123456789123+01:60").unwrap();
    assert_eq!(a.format(), "2026-01-02T03:04:05.123456789+02:00");
    assert_eq!(a.add_nanos(3).sub_nanos(&a), 3);
    for text in [
        "no",
        "2026-13-01T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:60Z",
        "2026-01-01T00:00:00+25:00",
        "2026-01-01T00:00:00+01:61",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T00:00:00Zx",
        "2026/01-01T00:00:00Z",
    ] {
        assert!(Time::parse(text).is_err(), "{text}");
    }
    let run = Run {
        started_at: zero.clone(),
        finished_at: Time::parse("9999-12-31T23:59:59Z").unwrap(),
        ..Run::default()
    };
    assert_eq!(run.duration(), i64::MAX);
    let run = Run {
        started_at: run.finished_at,
        finished_at: zero.add_nanos(-1),
        ..Run::default()
    };
    assert_eq!(run.duration(), i64::MIN);
    let raw = GoString(vec![0xe2, 0x82]);
    assert_eq!(raw.text(), "��");
    assert_eq!(format!("{raw}"), "��");
}

#[test]
fn json_fields_duplicates_and_errors() {
    let run=Run::from_json(br#"{"ID":"a","id":null,"status":"other","trigger":"other","exit_code":3,"exit_code":null,"warnings":[null,"<>&\u2028"],"truncated":true,"finished_at":null,"unknown":1e9999}"#).unwrap();
    assert_eq!(run.id, GoString::from("a"));
    assert_eq!(run.exit_code, None);
    assert!(run.truncated);
    assert_eq!(run.warnings[0], GoString::default());
    let encoded = String::from_utf8(run.json().unwrap()).unwrap();
    assert!(encoded.contains("\\u003c\\u003e\\u0026\\u2028"));
    assert!(!encoded.ends_with('\n'));
    assert_eq!(Run::from_json(b"null").unwrap(), Run::default());
    for text in [
        b"".as_slice(),
        b"{",
        b"[]",
        b"1",
        b"true",
        b"\"x\"",
        b"{}x",
        br#"{"id":3}"#,
        br#"{"status":3}"#,
        br#"{"trigger":true}"#,
        br#"{"warnings":false}"#,
        br#"{"warnings":[{}]}"#,
        br#"{"exit_code":1.1}"#,
        br#"{"truncated":2}"#,
        br#"{"started_at":3}"#,
        br#"{"id":"\q"}"#,
        br#"{"x":truX}"#,
        br#"{"x":01}"#,
        br#"{"x":true,}"#,
        br#"{"x" 3}"#,
        br#"{"x":[1 2]}"#,
    ] {
        assert!(Run::from_json(text).is_err(), "{text:?}");
    }
    let run = Run::from_json(br#"{"started_at":"2026-01-01T00:00:00+24:00"}"#).unwrap();
    assert!(
        run.json()
            .unwrap_err()
            .to_string()
            .contains("timezone hour")
    );
}

#[test]
fn outcomes_capture_draining_and_repeated_close() {
    for (outcome, status, code) in [
        (None, STATUS_SUCCEEDED, Some(0)),
        (
            Some(TaskError::exit("exit status 7", 7)),
            STATUS_FAILED,
            Some(7),
        ),
        (
            Some(TaskError::exit("signal: killed", -1)),
            STATUS_FAILED,
            None,
        ),
        (Some(TaskError::new("missing shell")), STATUS_FAILED, None),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let log = new(temp.path());
        let rec = start(&log, "/srv/a", "one");
        let mut out = rec.stdout();
        let mut err = rec.stderr();
        out.write_all(b"first").unwrap();
        err.write_all(b"warning\n").unwrap();
        out.write_all(b" done\nlast").unwrap();
        rec.warn("warning");
        let live = log.get(rec.id().clone()).unwrap();
        assert_eq!(live.status, GoString::from(STATUS_RUNNING));
        assert_eq!(live.duration(), 0);
        rec.finish(outcome.as_ref()).unwrap();
        let run = log.get(rec.id().clone()).unwrap();
        assert_eq!(run.status, GoString::from(status));
        assert_eq!(run.exit_code, code);
        assert_eq!(run.warnings, vec![GoString::from("warning")]);
        assert_eq!(
            fs::read(log.output_path(&run)).unwrap(),
            b"[err] warning\n[out] first done\n[out] last\n"
        );
        assert!(
            rec.finish(None)
                .unwrap_err()
                .to_string()
                .contains("file already closed")
        );
        assert_eq!(out.write(b"still drained\n").unwrap(), 14);
        assert!(
            rec.finish(None)
                .unwrap_err()
                .to_string()
                .contains("writing run output")
        );
    }
    let temp = tempfile::tempdir().unwrap();
    let log = Log::new(temp.path());
    let rec = start(&log, "/srv/a", "one");
    rec.reject("unauthorized").unwrap();
    assert_eq!(
        log.get(rec.id().clone()).unwrap().status,
        GoString::from(STATUS_BLOCKED)
    );
    let rec = log
        .start(StartOptions {
            dir: "/srv/a".into(),
            command: "one".into(),
            max_output_bytes: 30,
            warnings: vec!["initial".into()],
            ..StartOptions::default()
        })
        .unwrap();
    let mut out = rec.stdout();
    for line in [b"first\n".as_slice(), b"second\n", b"third\n", b"fourth\n"] {
        out.write_all(line).unwrap();
    }
    out.flush().unwrap();
    rec.finish(None).unwrap();
    let run = log.get(rec.id().clone()).unwrap();
    assert!(run.truncated);
    assert_eq!(
        fs::read(log.output_path(&run)).unwrap(),
        b"[out] first\n[out] second\n[cron-person] output truncated after 30 bytes\n"
    );
}

#[test]
fn full_chunks_and_arbitrary_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let log = Log::new(temp.path());
    let rec = start(&log, "/srv/a", "one");
    rec.stdout().write_all(&vec![b'q'; 65536]).unwrap();
    let run = log.get(rec.id().clone()).unwrap();
    assert_eq!(fs::metadata(log.output_path(&run)).unwrap().len(), 65543);
    rec.stderr()
        .write_all(&[vec![b'e'; 65546], b"\n".to_vec()].concat())
        .unwrap();
    rec.stdout()
        .write_all(&[0xff, 0, 0xe2, 0x82, b'\n', b'\n'])
        .unwrap();
    rec.finish(None).unwrap();
    let mut output = Vec::new();
    log.write_output(&mut output, &run, 0).unwrap();
    assert!(
        output.ends_with(&[b"[out] ".as_slice(), &[0xff, 0, 0xe2, 0x82], b"\n[out] \n"].concat())
    );
}

#[test]
fn list_get_filters_limit_and_foreign_directories() {
    let temp = tempfile::tempdir().unwrap();
    let log = Log::new(temp.path());
    let a = finish(&log, "/srv/a", "one");
    let b = finish(&log, "/srv/b", "one");
    let c = finish(&log, "/srv/a", "two");
    let d = finish(&log, "/srv/a", "one");
    assert_eq!(
        log.list(&Filter::default())
            .unwrap()
            .iter()
            .map(|r| &r.id)
            .collect::<Vec<_>>(),
        vec![&d.id, &c.id, &b.id, &a.id]
    );
    assert_eq!(
        log.list(&Filter {
            dir: "/srv/a".into(),
            ..Filter::default()
        })
        .unwrap()
        .len(),
        3
    );
    assert_eq!(
        log.list(&Filter {
            task_id: a.task_id.clone(),
            limit: 1,
            ..Filter::default()
        })
        .unwrap(),
        vec![d.clone()]
    );
    assert!(
        log.list(&Filter {
            dir: "/none".into(),
            ..Filter::default()
        })
        .unwrap()
        .is_empty()
    );
    assert!(
        log.list(&Filter {
            dir: "/srv/b".into(),
            task_id: a.task_id.clone(),
            ..Filter::default()
        })
        .unwrap()
        .is_empty()
    );
    for id in [
        "",
        ".",
        "..",
        "missing",
        "../20260101T000000.000000Z-x",
        "20260101T000000.000000Z-x/y",
    ] {
        assert!(log.get(id).unwrap_err().is_not_found());
    }
    let incomplete = "99990101T000000.000000Z-x";
    fs::create_dir(temp.path().join(a.task_id.text()).join(incomplete)).unwrap();
    assert!(
        log.list(&Filter {
            limit: 1,
            ..Filter::default()
        })
        .unwrap()
        .is_empty()
    );
    fs::create_dir(temp.path().join(a.task_id.text()).join("notes")).unwrap();
    fs::write(temp.path().join("foreign"), b"x").unwrap();
    assert_eq!(log.get(a.id.clone()).unwrap(), a);
    fs::remove_file(
        temp.path()
            .join(d.task_id.text())
            .join(d.id.text())
            .join("run.lock"),
    )
    .unwrap();
    assert_eq!(
        log.get(d.id.clone()).unwrap().status,
        GoString::from(STATUS_SUCCEEDED)
    );
    let task_path = temp.path().join(a.task_id.text()).join("task.json");
    fs::write(&task_path, b"{").unwrap();
    assert!(
        log.list(&Filter {
            dir: "x".into(),
            ..Filter::default()
        })
        .unwrap_err()
        .to_string()
        .contains("parsing")
    );
    fs::remove_file(task_path).unwrap();
    assert!(
        log.list(&Filter {
            dir: "x".into(),
            ..Filter::default()
        })
        .unwrap_err()
        .to_string()
        .contains("reading")
    );
    let meta = temp
        .path()
        .join(a.task_id.text())
        .join(a.id.text())
        .join("meta.json");
    fs::write(meta, b"{").unwrap();
    assert!(
        log.get(a.id.clone())
            .unwrap_err()
            .to_string()
            .contains("parsing")
    );
    assert!(
        Log::new(temp.path().join("absent"))
            .list(&Filter::default())
            .unwrap()
            .is_empty()
    );
    assert!(
        Log::new(temp.path().join("absent"))
            .get(a.id)
            .unwrap_err()
            .is_not_found()
    );
}

#[test]
fn pruning_age_size_creation_grace_and_latest() {
    let temp = tempfile::tempdir().unwrap();
    let log = Log::new(temp.path());
    let task = task_id(b"/srv/a", b"one");
    for (id, status) in [
        ("20200101T000000.000000Z-a", STATUS_RUNNING),
        ("20200102T000000.000000Z-b", STATUS_SUCCEEDED),
        ("20200103T000000.000000Z-c", STATUS_SUCCEEDED),
    ] {
        metadata(temp.path(), &task, id, status);
    }
    let taskdir = temp.path().join(&task);
    fs::create_dir(taskdir.join("notes")).unwrap();
    let now = Time::parse("2020-01-03T00:00:00.500000Z").unwrap();
    fs::create_dir(taskdir.join("20200102T235959.000000Z-young")).unwrap();
    fs::create_dir(taskdir.join("20200101T010000.000000Z-abandoned")).unwrap();
    log.prune(Retention::default(), now.clone()).unwrap();
    assert_eq!(log.list(&Filter::default()).unwrap().len(), 3);
    log.prune(
        Retention {
            max_age: 3_600_000_000_000,
            max_bytes: 0,
        },
        now.clone(),
    )
    .unwrap();
    assert_eq!(log.list(&Filter::default()).unwrap().len(), 1);
    assert!(taskdir.join("20200102T235959.000000Z-young").exists());
    log.prune(
        Retention {
            max_bytes: 1,
            max_age: 0,
        },
        now.add_nanos(120_000_000_000),
    )
    .unwrap();
    assert!(!taskdir.join("20200102T235959.000000Z-young").exists());
    assert!(taskdir.join("notes").exists());
    for id in ["20200101T000000.000000Z-a", "20200102T000000.000000Z-b"] {
        metadata(temp.path(), &task, id, STATUS_SUCCEEDED);
    }
    log.prune(
        Retention {
            max_bytes: i64::MAX,
            max_age: 0,
        },
        now.clone(),
    )
    .unwrap();
    assert_eq!(log.list(&Filter::default()).unwrap().len(), 3);
    log.prune(
        Retention {
            max_bytes: 1,
            max_age: 0,
        },
        now,
    )
    .unwrap();
    assert_eq!(log.list(&Filter::default()).unwrap().len(), 1);
}

struct Failing;
impl Write for Failing {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("writer failed"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[test]
fn output_tail_follow_cancellation_and_errors() {
    let temp = tempfile::tempdir().unwrap();
    let log = Log::new(temp.path());
    let rec = start(&log, "/srv/a", "one");
    rec.stdout().write_all(b"early\nmore\n").unwrap();
    let run = log.get(rec.id().clone()).unwrap();
    let ctx = Context::new();
    ctx.cancel();
    assert_eq!(
        log.follow(&ctx, &mut Vec::new(), &run, 0, Duration::from_secs(30))
            .unwrap_err()
            .to_string(),
        "context canceled"
    );
    let ctx = Context::with_deadline(Instant::now());
    assert_eq!(
        log.follow(&ctx, &mut Vec::new(), &run, 1, Duration::from_secs(30))
            .unwrap_err()
            .to_string(),
        "context deadline exceeded"
    );
    let ctx = Context::new();
    let clone = ctx.clone();
    let log2 = log.clone();
    let r2 = run.clone();
    let follower = std::thread::spawn(move || {
        log2.follow(&clone, &mut Vec::new(), &r2, 0, Duration::from_secs(30))
    });
    ctx.cancel();
    assert_eq!(
        follower.join().unwrap().unwrap_err().to_string(),
        "context canceled"
    );
    let log2 = log.clone();
    let r2 = run.clone();
    let follower = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let end = log2
            .follow(
                &Context::new(),
                &mut bytes,
                &r2,
                1,
                Duration::from_millis(1),
            )
            .unwrap();
        (bytes, end)
    });
    rec.stderr().write_all(b"late\n").unwrap();
    rec.stdout().write_all(b"final").unwrap();
    rec.finish(Some(&TaskError::exit("exit status 4", 4)))
        .unwrap();
    let (bytes, end) = follower.join().unwrap();
    assert!(bytes.ends_with(b"[out] final\n"));
    assert_eq!(end.exit_code, Some(4));
    let mut out = Vec::new();
    log.write_output(&mut out, &run, 2).unwrap();
    assert_eq!(out, b"[err] late\n[out] final\n");
    assert_eq!(
        log.write_output(&mut Failing, &run, 1)
            .unwrap_err()
            .to_string(),
        "writer failed"
    );
    assert_eq!(
        log.write_output(&mut Failing, &run, 0)
            .unwrap_err()
            .to_string(),
        "reading run output: writer failed"
    );
    let missing = Run::default();
    assert!(
        log.write_output(&mut out, &missing, 0)
            .unwrap_err()
            .to_string()
            .contains("opening run output")
    );
    assert!(
        log.follow(&Context::new(), &mut out, &missing, 0, Duration::ZERO)
            .is_err()
    );
    fs::write(log.output_path(&run), b"a\r\nb\rc\nlast\r").unwrap();
    out.clear();
    log.write_output(&mut out, &run, 100).unwrap();
    assert_eq!(out, b"a\nb\rc\nlast\n");
    fs::write(log.output_path(&run), vec![b'x'; 65544]).unwrap();
    assert!(
        log.write_output(&mut out, &run, 1)
            .unwrap_err()
            .to_string()
            .contains("token too long")
    );
}

#[test]
fn setup_failures_and_final_metadata_failure() {
    let temp = tempfile::tempdir().unwrap();
    let blocked = temp.path().join("file");
    fs::write(&blocked, b"x").unwrap();
    let error = Log::new(blocked)
        .start(StartOptions::default())
        .unwrap_err();
    assert!(error.to_string().contains("creating run directory"));
    let log = Log::new(temp.path().join("runs"));
    let task = task_id(b"", b"");
    fs::create_dir_all(log.root().join(&task).join("task.json")).unwrap();
    let error = log.start(StartOptions::default()).unwrap_err();
    assert!(error.to_string().contains("committing"));
    let log = Log::new(temp.path().join("other"));
    let rec = start(&log, "/srv/a", "one");
    let run = log.get(rec.id().clone()).unwrap();
    let meta = log.output_path(&run).parent().unwrap().join("meta.json");
    fs::remove_file(&meta).unwrap();
    fs::create_dir(&meta).unwrap();
    rec.stdout().write_all(b"partial").unwrap();
    assert!(
        rec.finish(None)
            .unwrap_err()
            .to_string()
            .contains("recording run")
    );
    fs::remove_dir(&meta).unwrap();
    fs::write(meta, run.json().unwrap()).unwrap();
    let interrupted = log.get(rec.id().clone()).unwrap();
    assert_eq!(interrupted.status, GoString::from(STATUS_INTERRUPTED));
    assert_eq!(interrupted.duration(), 0);
    let file_root = Log::new(temp.path().join("file"));
    #[cfg(unix)]
    assert!(
        file_root
            .list(&Filter::default())
            .unwrap_err()
            .to_string()
            .contains("reading history")
    );
    #[cfg(windows)]
    {
        // Go aliases Windows ENOTDIR to ERROR_PATH_NOT_FOUND, so the scan is empty.
        assert!(file_root.list(&Filter::default()).unwrap().is_empty());
        let id = "20200101T000000.000000Z-missing";
        let error = file_root.get(id).unwrap_err();
        assert!(error.is_not_found());
        assert_eq!(
            error.error_bytes(),
            format!("run not found: {id}").as_bytes()
        );
    }
    assert_eq!(fs::read(file_root.root()).unwrap(), b"x");
}

#[test]
#[cfg(target_os = "linux")]
fn real_go_rust_native_lifecycle() {
    let root = std::env::var_os("CRON_PERSON_TEST_REFERENCE_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let status = std::process::Command::new("uv")
        .args([
            "run",
            "--no-project",
            "python",
            "rust/reference/history-native.py",
        ])
        .env("HISTORY_RUST_PROBE", probe_path::probe())
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success());
}
