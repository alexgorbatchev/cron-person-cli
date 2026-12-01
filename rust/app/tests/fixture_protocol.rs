#[path = "support/fixture.rs"]
mod fixture;

#[cfg(not(unix))]
#[test]
fn unsupported_platform_is_explicit() {
    let error = fixture::run(std::path::Path::new("unused"), &[], &[]).unwrap_err();
    assert!(error.to_string().contains("requires POSIX"));
    assert!(error.stdout.is_empty());
    assert!(error.stderr.is_empty());
}

#[cfg(unix)]
mod posix {
    use super::fixture;
    use serde_json::{Value, json};
    use std::{
        ffi::OsString,
        fs,
        io::Write as _,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        sync::atomic::AtomicI32,
    };

    // Run the public API in a fresh subprocess, avoiding global cwd/env mutation.
    #[test]
    fn fixture_subprocess() {
        if std::env::var_os("CRON_PERSON_FIXTURE_PROTOCOL_CHILD").is_none() {
            return;
        }
        let executable = PathBuf::from(std::env::var_os("FIXTURE_PROTOCOL_EXECUTABLE").unwrap());
        let args: Vec<String> =
            serde_json::from_str(&std::env::var("FIXTURE_PROTOCOL_ARGS").unwrap()).unwrap();
        let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
        let aliases = [PathBuf::from("/external/original")];
        let pending: i32 = std::env::var("FIXTURE_PROTOCOL_PENDING_SIGNAL")
            .unwrap_or_else(|_| "0".into())
            .parse()
            .unwrap();
        let capture = std::env::var_os("FIXTURE_PROTOCOL_CAPTURE_DIRECTORY").map(PathBuf::from);
        let output = if let Some(capture) = capture {
            fixture::run_with_capture(
                &executable,
                &args,
                &aliases,
                &AtomicI32::new(pending),
                Some(&capture),
            )
        } else if pending == 0 {
            fixture::run(&executable, &args, &aliases)
        } else {
            fixture::run_with_cancellation(&executable, &args, &aliases, &AtomicI32::new(pending))
        };
        let result = match output {
            Ok(output) => {
                json!({ "ok": true, "code": output.status.code(), "stdout": output.stdout, "stderr": output.stderr })
            }
            Err(error) => {
                json!({ "ok": false, "error": error.to_string(), "stdout": error.stdout, "stderr": error.stderr })
            }
        };
        fs::write("capture.json", serde_json::to_vec(&result).unwrap()).unwrap();
    }

    fn invoke(work: &Path, scenario: &str, executable: &str, args: &[&str], stdin: &[u8]) -> Value {
        invoke_pending(work, scenario, executable, args, stdin, 0)
    }

    fn invoke_pending(
        work: &Path,
        scenario: &str,
        executable: &str,
        args: &[&str],
        stdin: &[u8],
        pending: i32,
    ) -> Value {
        invoke_options(work, scenario, executable, args, stdin, pending, None)
    }

    fn fixture_command(
        work: &Path,
        scenario: &str,
        executable: &str,
        args: &[&str],
        pending: i32,
        capture: Option<&Path>,
    ) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "posix::fixture_subprocess", "--nocapture"])
            .env("CRON_PERSON_FIXTURE_PROTOCOL_CHILD", "1")
            .env("FIXTURE_PROTOCOL_EXECUTABLE", executable)
            .env("FIXTURE_PROTOCOL_PENDING_SIGNAL", pending.to_string())
            .env(
                "FIXTURE_PROTOCOL_ARGS",
                serde_json::to_string(args).unwrap(),
            )
            .env("CRON_FIXTURE", scenario)
            .env_remove("FIXTURE_PROTOCOL_CAPTURE_DIRECTORY")
            .current_dir(work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(capture) = capture {
            command.env("FIXTURE_PROTOCOL_CAPTURE_DIRECTORY", capture);
        }
        command
    }

    fn invoke_options(
        work: &Path,
        scenario: &str,
        executable: &str,
        args: &[&str],
        stdin: &[u8],
        pending: i32,
        capture: Option<&Path>,
    ) -> Value {
        let mut child = fixture_command(work, scenario, executable, args, pending, capture)
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "fixture child: {output:?}");
        serde_json::from_slice(&fs::read(work.join("capture.json")).unwrap()).unwrap()
    }

    fn shell(work: &Path, scenario: &str, script: &str) -> Value {
        invoke(work, scenario, "/bin/sh", &["-c", script], &[])
    }

    fn observations(work: &Path) -> Vec<Value> {
        serde_json::from_slice(&fs::read(work.join("observations.json")).unwrap()).unwrap()
    }

    fn entry<'a>(entries: &'a [Value], path: &str) -> &'a Value {
        entries.iter().find(|entry| entry["path"] == path).unwrap()
    }

    fn bytes(value: &Value, key: &str) -> Vec<u8> {
        serde_json::from_value(value[key].clone()).unwrap()
    }

    #[test]
    fn streams_stdin_aliases_status_and_postorder_are_observed() {
        let work = tempfile::tempdir().unwrap();
        let result = invoke(
            work.path(),
            "empty",
            "/bin/sh",
            &[
                "-c",
                "cat; printf '\\000\\377/external/original'; printf err >&2; exit 7",
            ],
            b"in\0\xff",
        );
        assert_eq!(result["ok"], true);
        assert_eq!(result["code"], 7);
        assert_eq!(bytes(&result, "stdout"), b"in\0\xff\0\xff[EXE]");
        assert_eq!(bytes(&result, "stderr"), b"err");
        assert!(!work.path().join("fixture").exists());
        let entries = observations(work.path());
        let paths: Vec<_> = entries
            .iter()
            .map(|v| v["path"].as_str().unwrap())
            .collect();
        assert_eq!(
            paths,
            [
                "bin/crontab",
                "bin",
                "crontab",
                "home/project/.cronrc",
                "home/project",
                "home"
            ]
        );
        assert_eq!(entry(&entries, "bin/crontab")["mode"], 0o700);
        assert_eq!(
            entry(&entries, "bin/crontab")["text"],
            "#![EXE]\nif [ \"$1\" = \"-l\" ]; then cat \"$FIXTURE_CRONTAB\"; else cat \"$1\" > \"$FIXTURE_CRONTAB\"; fi\n"
        );
        assert_eq!(entry(&entries, "home/project/.cronrc")["mode"], 0o600);
        assert_eq!(
            entry(&entries, "home/project/.cronrc")["text"],
            "# Fixture\nGREETING=\"hello world\"\n* * * * * printf \"%s\\n\" \"$GREETING\"\n@daily echo daily\n"
        );
        let raw = fs::read_to_string(work.path().join("observations.json")).unwrap();
        assert!(raw.starts_with("[\n  {\n    \"path\": \"bin/crontab\",\n    \"mode\": 448,\n    \"type\": \"file\",\n    \"text\": "));
        assert!(raw.ends_with("\n  }\n]\n"));
    }

    #[test]
    fn binary_files_bom_symlinks_and_observable_modes_are_preserved() {
        let work = tempfile::tempdir().unwrap();
        let result = shell(
            work.path(),
            "empty",
            "mkdir -m 700 nested; printf '\\377' > nested/raw; chmod 640 nested/raw; printf '\\357\\273\\277hello' > bom; chmod 600 bom; ln -s nested/raw link; : > '😀'; : > '\u{e000}'; chmod 600 '😀' '\u{e000}'",
        );
        assert_eq!(result["ok"], true);
        let entries = observations(work.path());
        assert_eq!(entry(&entries, "home/project/nested/raw")["base64"], "/w==");
        assert_eq!(entry(&entries, "home/project/nested/raw")["mode"], 0o640);
        assert_eq!(entry(&entries, "home/project/bom")["text"], "hello");
        assert_eq!(entry(&entries, "home/project/link")["target"], "nested/raw");
        assert_eq!(entry(&entries, "home/project/link")["type"], "symlink");
        let raw = entries
            .iter()
            .position(|entry| entry["path"] == "home/project/nested/raw")
            .unwrap();
        let directory = entries
            .iter()
            .position(|entry| entry["path"] == "home/project/nested")
            .unwrap();
        assert!(raw < directory);
        let astral = entries
            .iter()
            .position(|entry| entry["path"] == "home/project/😀")
            .unwrap();
        let private_use = entries
            .iter()
            .position(|entry| entry["path"] == "home/project/\u{e000}")
            .unwrap();
        assert!(astral < private_use, "JavaScript sorts UTF-16 code units");
    }

    #[test]
    fn scenario_files_environment_and_orphan_cwd_match_the_protocol() {
        for scenario in [
            "allowed",
            "changed",
            "invalid",
            "missing",
            "no-file",
            "orphan",
            "corrupt-store",
            "config-invalid",
        ] {
            let work = tempfile::tempdir().unwrap();
            let result = shell(
                work.path(),
                scenario,
                "printf '%s\\n%s\\n%s\\n' \"$PWD\" \"$TZ\" \"$SHELL\"; crontab -l",
            );
            assert_eq!(result["ok"], true, "{scenario}: {result}");
            let cwd = work
                .path()
                .canonicalize()
                .unwrap()
                .join(if scenario == "orphan" {
                    "fixture/home"
                } else {
                    "fixture/home/project"
                });
            assert_eq!(
                bytes(&result, "stdout"),
                format!(
                    "{}\nUTC\n[EXE]\n# unrelated user entry\n0 0 * * * echo existing\n",
                    cwd.display()
                )
                .as_bytes()
            );
            let entries = observations(work.path());
            let cron = entries
                .iter()
                .find(|entry| entry["path"] == "home/project/.cronrc");
            match scenario {
                "missing" | "no-file" | "orphan" => assert!(cron.is_none()),
                "invalid" => assert_eq!(cron.unwrap()["text"], "bad schedule\n"),
                "changed" => assert!(
                    cron.unwrap()["text"]
                        .as_str()
                        .unwrap()
                        .ends_with("# changed\n")
                ),
                _ => assert!(cron.is_some()),
            }
            if scenario == "corrupt-store" {
                assert_eq!(
                    entry(&entries, "state/cron-person/allowed.json")["text"],
                    "not json\n"
                );
            } else if scenario != "no-file" {
                let store = entry(&entries, "state/cron-person/allowed.json")["text"]
                    .as_str()
                    .unwrap();
                assert!(store.starts_with("[\n  {\n    \"dir\": "));
                assert!(store.contains("\n    \"hash\": "));
                assert!(
                    store.ends_with("\n    \"allowed_at\": \"2026-01-01T00:00:00Z\"\n  }\n]\n")
                );
            }
            if scenario == "config-invalid" {
                assert_eq!(
                    entry(&entries, "config/cron-person/config.json")["text"],
                    "{\"unknown\":true}\n"
                );
            }
            assert!(!work.path().join("fixture").exists());
        }
    }

    #[test]
    fn history_ids_are_validated_then_normalized_in_files_and_streams() {
        let work = tempfile::tempdir().unwrap();
        let result = shell(
            work.path(),
            "history",
            "for f in \"$XDG_STATE_HOME\"/cron-person/runs/*/*/meta.json; do printf '%s\\n' \"$f\"; done",
        );
        assert_eq!(result["ok"], true);
        let stdout = String::from_utf8(bytes(&result, "stdout")).unwrap();
        assert!(stdout.ends_with("/cron-person/runs/<task:echo recorded>/<run-id>/meta.json\n"));
        let entries = observations(work.path());
        let meta = entry(
            &entries,
            "state/cron-person/runs/<task:echo recorded>/<run-id>/meta.json",
        );
        let text = meta["text"].as_str().unwrap();
        assert!(
            text.starts_with("{\"id\":\"<run-id>\",\"task_id\":\"<task:echo recorded>\",\"dir\":")
        );
        assert!(text.ends_with("\"exit_code\":0}\n"));
    }

    #[test]
    fn wrong_task_and_run_identity_fail_before_normalization_and_clean_up() {
        for (script, diagnostic) in [
            (
                "for f in \"$XDG_STATE_HOME\"/cron-person/runs/*/task.json; do printf '{\"dir\":\"wrong\",\"command\":\"echo recorded\"}\\n' > \"$f\"; done; printf retained",
                "incorrect task directory identity",
            ),
            (
                "for f in \"$XDG_STATE_HOME\"/cron-person/runs/*/*/meta.json; do sed 's/\"task_id\":\"[^\"]*\"/\"task_id\":\"wrong\"/' \"$f\" > replacement; mv replacement \"$f\"; done; printf retained",
                "incorrect recorded task identity",
            ),
            (
                "for f in \"$XDG_STATE_HOME\"/cron-person/runs/*/*/meta.json; do dir=${f%/meta.json}; base=${dir%/*}; sed 's/20260101T000000.000000Z-01020304/bad/' \"$f\" > replacement; mv \"$dir\" \"$base/bad\"; mv replacement \"$base/bad/meta.json\"; done; printf retained",
                "incorrect run identifier format",
            ),
        ] {
            let work = tempfile::tempdir().unwrap();
            let result = shell(work.path(), "history", script);
            assert_eq!(result["ok"], false);
            assert!(result["error"].as_str().unwrap().contains(diagnostic));
            assert_eq!(bytes(&result, "stdout"), b"retained");
            assert!(!work.path().join("observations.json").exists());
            assert!(!work.path().join("fixture").exists());
        }
    }

    #[test]
    fn launch_observation_and_cleanup_errors_are_not_hidden() {
        let work = tempfile::tempdir().unwrap();
        let result = invoke(
            work.path(),
            "empty",
            "/owned-missing-fixture-target",
            &[],
            &[],
        );
        assert_eq!(result["ok"], false);
        assert!(!work.path().join("fixture").exists());

        fs::create_dir(work.path().join("observations.json")).unwrap();
        let result = shell(work.path(), "empty", "printf retained; printf error >&2");
        assert_eq!(result["ok"], false);
        assert_eq!(bytes(&result, "stdout"), b"retained");
        assert_eq!(bytes(&result, "stderr"), b"error");
        assert!(!work.path().join("fixture").exists());
        fs::remove_dir(work.path().join("observations.json")).unwrap();

        let result = shell(
            work.path(),
            "empty",
            "root=${FIXTURE_CRONTAB%/crontab}; cd /; rm -rf \"$root\"; printf retained",
        );
        assert_eq!(result["ok"], false);
        assert!(
            result["error"]
                .as_str()
                .unwrap()
                .contains("removing owned fixture")
        );
        assert_eq!(bytes(&result, "stdout"), b"retained");
        assert!(!work.path().join("fixture").exists());
    }

    #[test]
    fn occupied_fixture_is_never_adopted_or_removed() {
        let work = tempfile::tempdir().unwrap();
        fs::create_dir(work.path().join("fixture")).unwrap();
        fs::write(work.path().join("fixture/owned-elsewhere"), b"retain").unwrap();
        let result = shell(work.path(), "empty", "printf must-not-execute");
        assert_eq!(result["ok"], false);
        assert!(bytes(&result, "stdout").is_empty());
        assert_eq!(
            fs::read(work.path().join("fixture/owned-elsewhere")).unwrap(),
            b"retain"
        );
    }

    #[test]
    fn cancellation_before_spawn_preserves_fixture_ownership_and_cleanup() {
        for signal in [libc::SIGTERM, libc::SIGINT] {
            let work = tempfile::tempdir().unwrap();
            let marker = work.path().join("must-not-run");
            let result = invoke_pending(
                work.path(),
                "history",
                "/bin/sh",
                &[
                    "-c",
                    "printf executed > \"$1\"",
                    "--",
                    marker.to_str().unwrap(),
                ],
                &[],
                signal,
            );
            assert_eq!(result["ok"], false);
            assert!(
                result["error"]
                    .as_str()
                    .unwrap()
                    .contains("cancelled before target spawn")
            );
            assert!(bytes(&result, "stdout").is_empty());
            assert!(bytes(&result, "stderr").is_empty());
            assert!(!marker.exists());
            assert!(!work.path().join("fixture").exists());
            assert!(!work.path().join("observations.json").exists());
        }
    }

    #[test]
    fn raw_capture_is_visible_before_completion_and_keeps_unnormalized_bytes() {
        use std::{
            os::unix::fs::PermissionsExt as _,
            thread,
            time::{Duration, Instant},
        };
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("cwd");
        let capture = root.path().join("actual");
        fs::create_dir(&work).unwrap();
        fs::create_dir(&capture).unwrap();
        let release = root.path().join("release");
        // The target also exits on its own after five sleeps if the observer fails.
        let script = "printf 'raw\\000\\377/external/original'; printf 'err\\376' >&2; count=0; while [ ! -f \"$1\" ] && [ \"$count\" -lt 5 ]; do sleep 1; count=$((count+1)); done; printf tail; printf end >&2; exit 7";
        let mut child = fixture_command(
            &work,
            "empty",
            "/bin/sh",
            &["-c", script, "--", release.to_str().unwrap()],
            0,
            Some(&capture),
        )
        .spawn()
        .unwrap();
        drop(child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        let visible = loop {
            let out = fs::read(capture.join("raw.stdout"));
            let err = fs::read(capture.join("raw.stderr"));
            if matches!(out.as_deref(), Ok(bytes) if bytes == b"raw\0\xff/external/original")
                && matches!(err.as_deref(), Ok(bytes) if bytes == b"err\xfe")
            {
                break child.try_wait().map(|status| status.is_none());
            }
            if Instant::now() >= deadline {
                break Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("raw capture was not visible before completion: {out:?}, {err:?}"),
                ));
            }
            thread::sleep(Duration::from_millis(2));
        };
        // Release and reap before making assertions about the live observation.
        let released = fs::write(&release, b"release");
        let output = child.wait_with_output().unwrap();
        released.unwrap();
        assert!(
            visible.unwrap(),
            "capture must be persisted while target is alive"
        );
        assert!(output.status.success(), "fixture child: {output:?}");
        let result: Value =
            serde_json::from_slice(&fs::read(work.join("capture.json")).unwrap()).unwrap();
        assert_eq!(result["ok"], true);
        assert_eq!(result["code"], 7);
        assert_eq!(bytes(&result, "stdout"), b"raw\0\xff[EXE]tail");
        assert_eq!(bytes(&result, "stderr"), b"err\xfeend");
        assert_eq!(
            fs::read(capture.join("raw.stdout")).unwrap(),
            b"raw\0\xff/external/originaltail"
        );
        assert_eq!(fs::read(capture.join("raw.stderr")).unwrap(), b"err\xfeend");
        for name in ["raw.stdout", "raw.stderr"] {
            assert_eq!(
                fs::metadata(capture.join(name))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert!(!work.join("fixture").exists());
        assert!(
            observations(&work)
                .iter()
                .all(|item| !item["path"].as_str().unwrap().contains("raw.std"))
        );
    }

    #[test]
    fn invalid_or_occupied_capture_never_spawns_or_overwrites() {
        use std::os::unix::fs::symlink;
        for invalid in [
            "relative",
            "inside",
            "symlink-inside",
            "missing",
            "file",
            "occupied",
        ] {
            let root = tempfile::tempdir().unwrap();
            let work = root.path().join("cwd");
            let capture = root.path().join("actual");
            fs::create_dir(&work).unwrap();
            fs::create_dir(&capture).unwrap();
            let directory = match invalid {
                "relative" => PathBuf::from("relative-capture"),
                "inside" => {
                    let path = work.join("capture");
                    fs::create_dir(&path).unwrap();
                    path
                }
                "symlink-inside" => {
                    symlink(&work, root.path().join("alias")).unwrap();
                    root.path().join("alias")
                }
                "missing" => root.path().join("missing"),
                "file" => {
                    let path = root.path().join("file");
                    fs::write(&path, b"retain").unwrap();
                    path
                }
                "occupied" => {
                    fs::write(capture.join("raw.stderr"), b"retain").unwrap();
                    capture.clone()
                }
                _ => unreachable!(),
            };
            let marker = root.path().join("must-not-run");
            let result = invoke_options(
                &work,
                "empty",
                "/bin/sh",
                &[
                    "-c",
                    "printf executed > \"$1\"",
                    "--",
                    marker.to_str().unwrap(),
                ],
                &[],
                0,
                Some(&directory),
            );
            assert_eq!(result["ok"], false, "{invalid}: {result}");
            assert!(bytes(&result, "stdout").is_empty());
            assert!(!marker.exists());
            assert!(!work.join("fixture").exists());
            if invalid == "occupied" {
                assert_eq!(fs::read(capture.join("raw.stderr")).unwrap(), b"retain");
                assert_eq!(fs::read(capture.join("raw.stdout")).unwrap(), b"");
            }
        }
    }

    #[test]
    fn capture_survives_launch_and_postcapture_observation_failures() {
        for launch in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let work = root.path().join("cwd");
            let capture = root.path().join("actual");
            fs::create_dir(&work).unwrap();
            fs::create_dir(&capture).unwrap();
            if !launch {
                fs::create_dir(work.join("observations.json")).unwrap();
            }
            let result = invoke_options(
                &work,
                "empty",
                if launch {
                    "/owned-missing-fixture-target"
                } else {
                    "/bin/sh"
                },
                &["-c", "printf retained; printf diagnostic >&2"],
                &[],
                0,
                Some(&capture),
            );
            assert_eq!(result["ok"], false);
            assert_eq!(
                fs::read(capture.join("raw.stdout")).unwrap(),
                if launch { b"".as_slice() } else { b"retained" }
            );
            assert_eq!(
                fs::read(capture.join("raw.stderr")).unwrap(),
                if launch {
                    b"".as_slice()
                } else {
                    b"diagnostic"
                }
            );
            assert!(!work.join("fixture").exists());
        }
    }

    #[test]
    fn pending_cancellation_retains_empty_capture_without_launching() {
        for signal in [libc::SIGTERM, libc::SIGINT] {
            let root = tempfile::tempdir().unwrap();
            let work = root.path().join("cwd");
            let capture = root.path().join("actual");
            fs::create_dir(&work).unwrap();
            fs::create_dir(&capture).unwrap();
            let marker = root.path().join("must-not-run");
            let result = invoke_options(
                &work,
                "empty",
                "/bin/sh",
                &[
                    "-c",
                    "printf executed > \"$1\"",
                    "--",
                    marker.to_str().unwrap(),
                ],
                &[],
                signal,
                Some(&capture),
            );
            assert_eq!(result["ok"], false);
            assert!(
                result["error"]
                    .as_str()
                    .unwrap()
                    .contains("cancelled before target spawn")
            );
            assert!(!marker.exists());
            assert!(!work.join("fixture").exists());
            assert_eq!(fs::read(capture.join("raw.stdout")).unwrap(), b"");
            assert_eq!(fs::read(capture.join("raw.stderr")).unwrap(), b"");
        }
    }
}
