//! Real process contracts; the optional differential suite executes a current,
//! source-fingerprinted Go binary. Expected scripts are never runtime fixtures.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const PATHS: &[&str] = &[
    "",
    "allow",
    "completion",
    "completion bash",
    "completion fish",
    "completion powershell",
    "completion zsh",
    "crontab",
    "crontab show",
    "crontab sync",
    "crontab uninstall",
    "dashboard",
    "deny",
    "dir",
    "dir allow",
    "dir check",
    "dir deny",
    "dir status",
    "exec",
    "help",
    "hook",
    "hook export",
    "skill",
    "status",
    "task",
    "task history",
    "task list",
    "task log",
    "task run",
    "__complete",
    "__completeNoDesc",
];

fn native() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_cron-person"))
}

fn reference() -> PathBuf {
    std::env::var_os("CRON_PERSON_GO_REFERENCE")
        .map(PathBuf::from)
        .expect("set CRON_PERSON_GO_REFERENCE to a current source-fingerprinted Go binary")
}

fn command(binary: &Path, args: &[String], agent: &str, log: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .args(args)
        .stdin(Stdio::null())
        .env("AGENT", agent)
        .env("COLUMNS", "80")
        .env("LC_ALL", "C")
        .env("RUST_ANYTHING_FALLBACK_LOG", log)
        .env_remove("RUST_ANYTHING_UNIT_HELP")
        .env_remove("BASH_COMP_DEBUG_FILE")
        .env_remove("CRON_PERSON_COMPLETION_DESCRIPTIONS")
        .env_remove("COBRA_COMPLETION_DESCRIPTIONS");
    command
}

fn execute(mut command: Command, log: &Path) -> Output {
    let result = command
        .output()
        .expect("execute and reap completion process");
    match fs::read(log) {
        Ok(bytes) => assert!(
            bytes.is_empty(),
            "completion invoked the original: {bytes:?}"
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => panic!("read fallback receipt: {error}"),
    }
    result
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn compare(go: &Path, values: &[String], agent: &str, log: &Path, config: &[(&str, &str)]) {
    let mut original = command(go, values, agent, log);
    let mut rust = command(native(), values, agent, log);
    for (key, value) in config {
        original.env(key, value);
        rust.env(key, value);
    }
    let original = execute(original, log);
    let rust = execute(rust, log);
    assert_eq!(
        rust.status, original.status,
        "status: {values:?}, {config:?}"
    );
    assert_eq!(
        rust.stdout, original.stdout,
        "stdout: {values:?}, {config:?}"
    );
    assert_eq!(
        rust.stderr, original.stderr,
        "stderr: {values:?}, {config:?}"
    );
}

#[test]
fn version_and_every_script_are_native() {
    let fixture = tempfile::tempdir().expect("create completion fixture");
    let log = fixture.path().join("fallback.log");
    for flag in ["--version", "-v", "--version=true"] {
        let output = execute(command(native(), &args(&[flag]), "1", &log), &log);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert!(output.stdout.len() > 1);
        assert!(output.stdout.ends_with(b"\n"));
        assert_eq!(
            output.stdout.iter().filter(|byte| **byte == b'\n').count(),
            1
        );
    }
    for shell in ["bash", "fish", "powershell", "zsh"] {
        for no_descriptions in [false, true] {
            let mut values = args(&["completion", shell]);
            if no_descriptions {
                values.push("--no-descriptions".into());
            }
            let result = execute(command(native(), &values, "1", &log), &log);
            assert!(result.status.success(), "{values:?}: {:?}", result.stderr);
            assert!(result.stderr.is_empty(), "{values:?}");
            let script = String::from_utf8(result.stdout).expect("script is UTF-8");
            assert!(script.contains(if no_descriptions {
                "__completeNoDesc"
            } else {
                "__complete"
            }));
            assert_eq!(script.contains("__completeNoDesc"), no_descriptions);
            assert!(!script.contains("%["), "unexpanded template: {shell}");
            assert!(script.ends_with('\n'));
        }
    }
}

#[test]
fn dynamic_protocol_and_error_channel_are_native() {
    let fixture = tempfile::tempdir().expect("create protocol fixture");
    let log = fixture.path().join("fallback.log");
    let root = execute(
        command(native(), &args(&["__complete", ""]), "1", &log),
        &log,
    );
    assert!(root.status.success());
    assert!(root.stdout.starts_with(b"allow\tAuthorize .cronrc"));
    assert!(root.stdout.ends_with(b":4\n"));
    assert_eq!(
        root.stderr,
        b"Completion ended with directive: ShellCompDirectiveNoFileComp\n"
    );
    let mut no_descriptions = command(native(), &args(&["__complete", ""]), "1", &log);
    no_descriptions.env("CRON_PERSON_COMPLETION_DESCRIPTIONS", "false");
    let plain = execute(no_descriptions, &log);
    assert!(plain.status.success());
    assert!(!plain.stdout.contains(&b'\t'));
    assert!(plain.stdout.starts_with(b"allow\ncompletion\n"));
    for (values, directive) in [
        (
            args(&["__complete", "task", "list", ""]),
            b":0\n".as_slice(),
        ),
        (
            args(&["__complete", "task", "--help=false", ""]),
            b":4\n".as_slice(),
        ),
    ] {
        let result = execute(command(native(), &values, "1", &log), &log);
        assert!(result.status.success());
        assert_eq!(result.stdout, directive);
    }
    for request in ["__complete", "__completeNoDesc"] {
        for path in ["", "task", "crontab", "dir"] {
            for suffix in [
                vec!["--", "--store", ""],
                vec!["--", "--config="],
                vec!["--", "--help=false"],
            ] {
                let mut values = args(&[request]);
                values.extend(path.split_whitespace().map(str::to_owned));
                values.extend(args(&suffix));
                let result = execute(command(native(), &values, "1", &log), &log);
                assert!(result.status.success(), "{values:?}");
                assert_eq!(result.stdout, b":0\n", "{values:?}");
                assert_eq!(
                    result.stderr, b"Completion ended with directive: ShellCompDirectiveDefault\n",
                    "{values:?}"
                );
            }
        }
        for path in [
            "skill",
            "completion bash",
            "completion fish",
            "completion powershell",
            "completion zsh",
        ] {
            for suffix in [vec![""], vec!["argument", ""], vec!["--", "argument", ""]] {
                let mut values = args(&[request]);
                values.extend(path.split_whitespace().map(str::to_owned));
                values.extend(args(&suffix));
                let result = execute(command(native(), &values, "1", &log), &log);
                assert!(result.status.success(), "{values:?}");
                assert_eq!(result.stdout, b":4\n", "{values:?}");
                assert_eq!(
                    result.stderr,
                    b"Completion ended with directive: ShellCompDirectiveNoFileComp\n",
                    "{values:?}"
                );
            }
            for flag in ["--config", "--store"] {
                let mut values = args(&[request]);
                values.extend(path.split_whitespace().map(str::to_owned));
                values.extend(args(&[flag, ""]));
                let result = execute(command(native(), &values, "1", &log), &log);
                assert!(result.status.success(), "{values:?}");
                assert_eq!(result.stdout, b":0\n", "{values:?}");
                assert_eq!(
                    result.stderr, b"Completion ended with directive: ShellCompDirectiveDefault\n",
                    "{values:?}"
                );
            }
        }
    }
    let error = execute(
        command(
            native(),
            &args(&["__complete", "--missing=value"]),
            "1",
            &log,
        ),
        &log,
    );
    assert!(error.status.success());
    assert_eq!(error.stdout, b":0\n");
    assert_eq!(error.stderr, b"[Debug] [Error] Subcommand 'cron-person' does not support flag 'missing'\nCompletion ended with directive: ShellCompDirectiveDefault\n");
    let empty = execute(command(native(), &args(&["__complete"]), "1", &log), &log);
    assert_eq!(empty.status.code(), Some(1));
    assert!(empty.stdout.is_empty());
    assert_eq!(
        empty.stderr,
        b"ERR: requires at least 1 arg(s), only received 0\n"
    );
}

#[test]
fn error_debug_file_appends_only_completion_errors() {
    let fixture = tempfile::tempdir().expect("create debug fixture");
    let log = fixture.path().join("fallback.log");
    let debug = fixture.path().join("debug.log");
    let values = args(&["__complete", "missing", ""]);
    let mut invocation = command(native(), &values, "1", &log);
    invocation.env("BASH_COMP_DEBUG_FILE", &debug);
    let result = execute(invocation, &log);
    assert!(result.status.success());
    assert_eq!(
        fs::read(&debug).expect("read newly created debug file"),
        b"[Debug] [Error] unable to find a command for arguments: [missing]\n"
    );
    fs::write(&debug, b"existing\n").expect("initialize existing debug file");
    let mut invocation = command(native(), &values, "1", &log);
    invocation.env("BASH_COMP_DEBUG_FILE", &debug);
    assert!(execute(invocation, &log).status.success());
    assert_eq!(
        fs::read(&debug).expect("read debug file"),
        b"existing\n[Debug] [Error] unable to find a command for arguments: [missing]\n"
    );
    assert_eq!(result.stdout, b":0\n");
    let mut invocation = command(native(), &values, "1", &log);
    invocation.env("BASH_COMP_DEBUG_FILE", fixture.path());
    let directory_error = execute(invocation, &log);
    assert_eq!(directory_error.status, result.status);
    assert_eq!(directory_error.stdout, result.stdout);
    assert_eq!(directory_error.stderr, result.stderr);
}

#[test]
fn hidden_protocol_command_retains_help_and_its_resolved_alias() {
    let fixture = tempfile::tempdir().expect("create hidden completion fixture");
    let log = fixture.path().join("fallback.log");
    for request in ["__complete", "__completeNoDesc"] {
        for target in ["__complete", "__completeNoDesc"] {
            for previous in [
                vec![],
                vec!["--help=false"],
                vec!["--help=invalid"],
                vec!["--unknown"],
                vec!["--store"],
                vec!["--"],
                vec!["word"],
                vec!["__complete"],
                vec!["__completeNoDesc"],
            ] {
                for partial in ["-", "--", "--h", "-h", "--help=", "--missing=", ""] {
                    let mut values = args(&[request, target]);
                    values.extend(args(&previous));
                    values.push(partial.into());
                    let result = execute(command(native(), &values, "1", &log), &log);
                    assert!(result.status.success(), "{values:?}");
                    let flag_completion = partial.starts_with('-') && !partial.contains('=');
                    let mut expected = String::new();
                    if flag_completion {
                        for (name, description) in [
                            (
                                "--config",
                                "Path to custom configuration file (default: $XDG_CONFIG_HOME/cron-person/config.json)",
                            ),
                            (
                                "--store",
                                "Path to custom authorization state file (default: $XDG_STATE_HOME/cron-person/allowed.json)",
                            ),
                            ("--help", "help for __complete"),
                            ("-h", "help for __complete"),
                        ] {
                            if name.starts_with(partial) {
                                expected.push_str(name);
                                if target == "__complete" {
                                    expected.push('\t');
                                    expected.push_str(description);
                                }
                                expected.push('\n');
                            }
                        }
                    }
                    expected.push_str(if flag_completion { ":4\n" } else { ":0\n" });
                    assert_eq!(result.stdout, expected.as_bytes(), "{values:?}");
                    assert_eq!(
                        result.stderr,
                        if flag_completion {
                            b"Completion ended with directive: ShellCompDirectiveNoFileComp\n"
                                .as_slice()
                        } else {
                            b"Completion ended with directive: ShellCompDirectiveDefault\n"
                                .as_slice()
                        },
                        "{values:?}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_version_and_all_shell_variants() {
    let go = reference();
    let fixture = tempfile::tempdir().expect("create differential fixture");
    let log = fixture.path().join("fallback.log");
    for agent in ["0", "1"] {
        for values in [
            vec!["--version"],
            vec!["-v"],
            vec!["--version=true"],
            vec!["--version=false"],
            vec!["--version", "--help"],
            vec!["--help=false", "--version"],
            vec!["--version=invalid"],
            vec!["--version", "missing"],
            vec!["--version", "--unknown"],
            vec!["task", "--version"],
            vec!["--store", "arbitrary", "--version"],
            vec!["--", "--version"],
        ] {
            compare(&go, &args(&values), agent, &log, &[]);
        }
        for shell in ["bash", "fish", "powershell", "zsh"] {
            for flags in [
                vec![],
                vec!["--no-descriptions"],
                vec!["--no-descriptions=true"],
                vec!["--no-descriptions=false"],
                vec!["--no-descriptions=0"],
                vec!["--no-descriptions=1", "--no-descriptions=false"],
                vec!["--no-descriptions=invalid"],
                vec!["extra"],
                vec!["--unknown"],
                vec!["--help"],
            ] {
                let mut values = args(&["completion", shell]);
                values.extend(args(&flags));
                compare(&go, &values, agent, &log, &[]);
            }
        }
    }
}

#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_dynamic_protocol_matrix() {
    let go = reference();
    let fixture = tempfile::tempdir().expect("create differential fixture");
    let log = fixture.path().join("fallback.log");
    for request in ["__complete", "__completeNoDesc"] {
        for path in PATHS {
            for partial in [
                "",
                "-",
                "--",
                "--h",
                "--c",
                "--config=",
                "argument",
                "--unknown=x",
            ] {
                let mut values = args(&[request]);
                values.extend(path.split_whitespace().map(str::to_owned));
                values.push(partial.to_owned());
                compare(&go, &values, "1", &log, &[]);
            }
            for suffix in [
                vec!["--", "--store", ""],
                vec!["--", "--config", ""],
                vec!["--", "--store="],
                vec!["--", "--config=state"],
                vec!["--", "--help=false"],
                vec!["--", "--missing", ""],
                vec!["--", "--missing=value"],
                vec!["--", "--store", "word", ""],
            ] {
                let mut values = args(&[request]);
                values.extend(path.split_whitespace().map(str::to_owned));
                values.extend(args(&suffix));
                compare(&go, &values, "1", &log, &[]);
            }
            for target in ["__complete", "__completeNoDesc"] {
                for partial in ["", "--", "--help=", "--missing=", "-h"] {
                    let mut values = args(&[request]);
                    values.extend(path.split_whitespace().map(str::to_owned));
                    values.extend(args(&[target, partial]));
                    compare(&go, &values, "1", &log, &[]);
                }
            }
        }
        for target in ["__complete", "__completeNoDesc"] {
            for previous in [
                vec!["--help=false"],
                vec!["--help=invalid"],
                vec!["--unknown"],
                vec!["--store"],
                vec!["--"],
                vec!["word"],
            ] {
                for partial in ["", "-", "--", "--h", "-h", "--help=", "--missing="] {
                    let mut values = args(&[request, target]);
                    values.extend(args(&previous));
                    values.push(partial.into());
                    compare(&go, &values, "1", &log, &[]);
                }
            }
        }
        for words in [
            vec![],
            vec!["missing", ""],
            vec!["help", "task", ""],
            vec!["help", "task", "missing", ""],
            vec!["help", "missing", ""],
            vec!["--help=false", ""],
            vec!["--version=false", ""],
            vec!["-hv", ""],
            vec!["--store", "value", ""],
            vec!["--store", ""],
            vec!["--config", "-"],
            vec!["--missing", ""],
            vec!["--missing", "--"],
            vec!["--missing=x", ""],
            vec!["--", "--missing="],
            vec!["--", "--store", ""],
            vec!["--", "word", "-"],
            vec!["task", "history", "--limit", ""],
            vec!["task", "history", "--limit=bad", ""],
            vec!["task", "history", "--limit", "bad", ""],
            vec!["task", "log", "-f=false", "--"],
            vec!["task", "log", "-f", ""],
            vec!["task", "log", "-f=invalid", ""],
            vec!["task", "log", "--", "-f", ""],
            vec!["dashboard", "--port", ""],
            vec!["dashboard", "--port=", ""],
            vec!["exec", "--trigger", ""],
            vec!["exec", "--run-id-file", ""],
            vec!["completion", "--no-descriptions", ""],
            vec!["completion", "bash", "--no-descriptions", ""],
            vec!["completion", "bash", "--no-descriptions=false", ""],
            vec!["skill", "argument", ""],
            vec!["skill", "--", "argument", ""],
            vec!["skill", "--config", ""],
            vec!["skill", "--store", ""],
            vec!["skill", "--config=state", ""],
            vec!["__complete", ""],
            vec!["__complete", "--"],
            vec!["__completeNoDesc", "--help", ""],
            vec!["-="],
            vec!["--="],
        ] {
            let mut values = args(&[request]);
            values.extend(args(&words));
            compare(&go, &values, "1", &log, &[]);
        }
    }
    for words in [
        vec!["--store", "state", "__complete", ""],
        vec!["--config=state", "__completeNoDesc", "--"],
        vec!["--help", "__complete", ""],
        vec!["--help=true", "__complete", ""],
        vec!["--store", "__complete", "__complete", ""],
    ] {
        compare(&go, &args(&words), "1", &log, &[]);
    }
}

#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_description_environment_and_debug_file() {
    let go = reference();
    let fixture = tempfile::tempdir().expect("create environment fixture");
    let log = fixture.path().join("fallback.log");
    for request in ["__complete", "__completeNoDesc"] {
        for config in [
            vec![],
            vec![("COBRA_COMPLETION_DESCRIPTIONS", "false")],
            vec![("CRON_PERSON_COMPLETION_DESCRIPTIONS", "False")],
            vec![("CRON_PERSON_COMPLETION_DESCRIPTIONS", "0")],
            vec![
                ("CRON_PERSON_COMPLETION_DESCRIPTIONS", "true"),
                ("COBRA_COMPLETION_DESCRIPTIONS", "false"),
            ],
            vec![
                ("CRON_PERSON_COMPLETION_DESCRIPTIONS", ""),
                ("COBRA_COMPLETION_DESCRIPTIONS", "f"),
            ],
            vec![
                ("CRON_PERSON_COMPLETION_DESCRIPTIONS", "invalid"),
                ("COBRA_COMPLETION_DESCRIPTIONS", "false"),
            ],
        ] {
            compare(&go, &args(&[request, ""]), "0", &log, &config);
        }
    }
    let mut debug_results = Vec::new();
    for (name, binary) in [("go", go.as_path()), ("rust", native())] {
        let debug = fixture.path().join(name);
        fs::write(&debug, b"prefix\n").expect("initialize debug fixture");
        let values = args(&["__complete", "missing", ""]);
        let mut invocation = command(binary, &values, "1", &log);
        invocation.env("BASH_COMP_DEBUG_FILE", &debug);
        let result = execute(invocation, &log);
        assert!(result.status.success());
        debug_results.push(fs::read(debug).expect("read debug fixture"));
    }
    assert_eq!(debug_results[0], debug_results[1]);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_stdout_failure_contracts() {
    let go = reference();
    let fixture = tempfile::tempdir().expect("create write-fault fixture");
    let log = fixture.path().join("fallback.log");
    for values in [
        args(&["--version"]),
        args(&["completion", "bash"]),
        args(&["__complete", ""]),
    ] {
        let mut outputs = Vec::new();
        for binary in [go.as_path(), native()] {
            let full = fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .expect("open actual failing output device");
            let mut invocation = command(binary, &values, "1", &log);
            invocation.stdout(full);
            outputs.push(execute(invocation, &log));
        }
        assert_eq!(outputs[0].status, outputs[1].status, "{values:?}");
        assert_eq!(outputs[0].stderr, outputs[1].stderr, "{values:?}");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_raw_argument_contracts() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let go = reference();
    let fixture = tempfile::tempdir().expect("create raw-argument fixture");
    let log = fixture.path().join("fallback.log");
    let raw = OsString::from_vec(vec![0xff]);
    for values in [
        vec![OsString::from("__complete"), raw.clone(), OsString::new()],
        vec![
            "__complete".into(),
            "--store".into(),
            raw.clone(),
            "--".into(),
        ],
        vec!["--store".into(), raw, "__complete".into(), OsString::new()],
    ] {
        let mut outputs = Vec::new();
        for binary in [go.as_path(), native()] {
            let mut invocation = command(binary, &[], "1", &log);
            invocation.args(&values);
            outputs.push(execute(invocation, &log));
        }
        assert_eq!(outputs[0].status, outputs[1].status, "{values:?}");
        assert_eq!(outputs[0].stdout, outputs[1].stdout, "{values:?}");
        assert_eq!(outputs[0].stderr, outputs[1].stderr, "{values:?}");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires a current source-fingerprinted Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_broken_pipe_contracts() {
    use std::os::{fd::OwnedFd, unix::net::UnixStream};

    let go = reference();
    let fixture = tempfile::tempdir().expect("create closed-pipe fixture");
    let log = fixture.path().join("fallback.log");
    for values in [
        args(&["--version"]),
        args(&["completion", "bash"]),
        args(&["__complete", ""]),
    ] {
        let mut outputs = Vec::new();
        for binary in [go.as_path(), native()] {
            let (writer, reader) = UnixStream::pair().expect("create output stream");
            drop(reader);
            let descriptor: OwnedFd = writer.into();
            let mut invocation = command(binary, &values, "1", &log);
            invocation.stdout(Stdio::from(descriptor));
            outputs.push(execute(invocation, &log));
        }
        assert_eq!(outputs[0].status, outputs[1].status, "{values:?}");
        assert_eq!(outputs[0].stderr, outputs[1].stderr, "{values:?}");
    }
}
