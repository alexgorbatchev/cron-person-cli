//! Source-level front-door contracts plus an opt-in executable comparison.
//! Operational passthrough tests parse arguments; they never execute a task.

#[allow(dead_code)]
#[path = "../src/cli.rs"]
mod cli;
#[allow(dead_code)]
#[path = "../src/help.rs"]
mod help;
#[allow(dead_code)]
#[path = "../src/output.rs"]
mod output;

use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use help::Request;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn selected(values: &[&str]) -> Option<Request> {
    cli::help_request(&args(values)).expect("valid metadata flags")
}

#[test]
fn discovery_precedes_late_help_flags_and_positional_validation() {
    let cases: &[(&[&str], &str)] = &[
        (&[], ""),
        (&[""], ""),
        (&["--", "unknown"], ""),
        (&["--help", "task"], ""),
        (&["--help=true", "task"], "task"),
        (&["-h", "task"], ""),
        (&["task", "--help", "run"], "task"),
        (&["task", "--help=true", "run"], "task run"),
        (&["task", "run", "extra", "--help"], "task run"),
        (&["task", "log", "--help"], "task log"),
        (&["task", "unknown", "--help"], "task"),
        (&["help", "task", "--help"], "help"),
        (&["help", "--", "task", "--help"], "task"),
        (&["help", "--", "--help"], ""),
        (&["help", "task", "", "run"], "task run"),
        (&["help", "--store", "/nowhere", "task"], "task"),
        (&["--store", "task", "--help"], ""),
        (
            &["task", "--limit", "20", "history", "--help"],
            "task history",
        ),
        (&["hook", "export", "--help"], "hook export"),
        (&["completion", "fish", "--help"], "completion fish"),
        (&["--version", "--help"], ""),
    ];
    for (argv, path) in cases {
        assert_eq!(selected(argv), Some(Request::Help(path)), "{argv:?}");
    }
    assert_eq!(selected(&["skill"]), Some(Request::Skill));
    assert_eq!(selected(&["skill", "--help=false"]), Some(Request::Skill));
    assert_eq!(
        selected(&["help", "missing", "another"]),
        Some(Request::UnknownTopic(args(&["missing", "another"])))
    );
    assert_eq!(
        selected(&[
            "exec",
            "--trigger=other",
            "--run-id-file=/nowhere",
            "--help"
        ]),
        Some(Request::Help("exec"))
    );
}

#[test]
fn invalid_flags_win_over_help_and_root_unknown_commands_win_over_flags() {
    let cases: &[(&[&str], &str)] = &[
        (&["--help", "--bad"], "unknown flag: --bad"),
        (&["--bad", "--help"], "unknown flag: --bad"),
        (
            &["unknown", "--help"],
            "unknown command \"unknown\" for \"cron-person\"",
        ),
        (
            &["task", "unknown"],
            "unknown command \"unknown\" for \"cron-person task\"",
        ),
        (
            &["skill", "extra"],
            "unknown command \"extra\" for \"cron-person skill\"",
        ),
        (
            &["task", "log", "--help", "--version"],
            "unknown flag: --version",
        ),
        (
            &["task", "run", "--trigger=manual", "--help"],
            "unknown flag: --trigger",
        ),
        (&["--help", "--store"], "flag needs an argument: --store"),
        (&["---help"], "bad flag syntax: ---help"),
        (&["--=help"], "bad flag syntax: --=help"),
        (&["-hx"], "unknown shorthand flag: 'x' in -x"),
        (&["-xh"], "unknown shorthand flag: 'x' in -xh"),
        (
            &["-h=bad"],
            "invalid argument \"bad\" for \"-h, --help\" flag: strconv.ParseBool: parsing \"bad\": invalid syntax",
        ),
        (
            &["task", "log", "--help=false"],
            "accepts 1 arg(s), received 0",
        ),
        (
            &["exec", "--help=true", "--help=false"],
            "requires at least 2 arg(s), only received 0",
        ),
    ];
    for (argv, error) in cases {
        assert_eq!(
            cli::help_request(&args(argv)).unwrap_err(),
            error.as_bytes(),
            "{argv:?}"
        );
    }
    assert_eq!(
        cli::help_request(&args(&["statu"])).unwrap_err(),
        b"unknown command \"statu\" for \"cron-person\"\n\nDid you mean this?\n\tstatus\n"
    );
    for (typo, suggestion) in [("skil", "skill"), ("complet", "completion")] {
        assert!(
            cli::help_request(&args(&[typo]))
                .unwrap_err()
                .ends_with(format!("\t{suggestion}\n").as_bytes()),
            "human listing visibility must not suppress suggestions"
        );
    }
}

#[test]
fn boolean_flags_repeat_and_preserve_pflag_value_syntax() {
    for (value, truth) in [
        ("1", true),
        ("t", true),
        ("T", true),
        ("TRUE", true),
        ("true", true),
        ("True", true),
        ("0", false),
        ("f", false),
        ("F", false),
        ("FALSE", false),
        ("false", false),
        ("False", false),
    ] {
        let option = format!("--help={value}");
        assert_eq!(
            selected(&["status", &option]),
            truth.then_some(Request::Help("status")),
            "{option}"
        );
    }
    assert_eq!(selected(&["status", "--help", "--help=false"]), None);
    assert_eq!(
        selected(&["status", "--help=false", "-hh"]),
        Some(Request::Help("status"))
    );
    assert_eq!(
        selected(&["task", "log", "-fh"]),
        Some(Request::Help("task log"))
    );
    for value in ["", "yes", " true", "trUE"] {
        let option = format!("--follow={value}");
        let error = cli::help_request(&args(&["task", "log", &option, "--help"])).unwrap_err();
        assert!(error.ends_with(b": invalid syntax"));
        assert!(String::from_utf8(error).unwrap().contains("-f, --follow"));
    }
}

#[test]
fn execution_and_attachment_flags_remain_interspersed_until_the_double_dash() {
    for argv in [
        vec![
            "cron-person",
            "exec",
            "--trigger",
            "manual",
            "dir",
            "echo ok",
        ],
        vec!["cron-person", "exec", "dir", "--trigger=manual", "echo ok"],
        vec![
            "cron-person",
            "exec",
            "dir",
            "echo ok",
            "--trigger",
            "manual",
        ],
    ] {
        let matches = cli::command().try_get_matches_from(&argv).unwrap();
        let exec = matches.subcommand_matches("exec").unwrap();
        assert_eq!(exec.get_one::<OsString>("trigger").unwrap(), "manual");
        assert_eq!(exec.get_one::<OsString>("run-id-file").unwrap(), "");
        assert_eq!(
            exec.get_many::<OsString>("args")
                .unwrap()
                .cloned()
                .collect::<Vec<_>>(),
            args(&["dir", "echo ok"])
        );
    }
    let matches = cli::command()
        .try_get_matches_from([
            "cron-person",
            "exec",
            "--trigger=cron",
            "dir",
            "--trigger=manual",
            "--run-id-file=first",
            "--run-id-file",
            "-second",
            "--",
            "echo",
            "--trigger=cron",
            "--run-id-file=literal",
        ])
        .unwrap();
    let exec = matches.subcommand_matches("exec").unwrap();
    assert_eq!(exec.get_one::<OsString>("trigger").unwrap(), "manual");
    assert_eq!(exec.get_one::<OsString>("run-id-file").unwrap(), "-second");
    assert_eq!(
        exec.get_many::<OsString>("args")
            .unwrap()
            .cloned()
            .collect::<Vec<_>>(),
        args(&["dir", "echo", "--trigger=cron", "--run-id-file=literal"])
    );
    let matches = cli::command()
        .try_get_matches_from(["cron-person", "exec", "dir", "echo ok"])
        .unwrap();
    assert_eq!(
        matches
            .subcommand_matches("exec")
            .unwrap()
            .get_one::<OsString>("trigger")
            .unwrap(),
        "cron"
    );
    let matches = cli::command()
        .try_get_matches_from([
            "cron-person",
            "task",
            "run",
            "dir",
            "--store=first",
            "echo ok",
            "--store=last",
            "--config",
            "-config",
            "--",
            "--store=literal",
        ])
        .unwrap();
    let run = matches
        .subcommand_matches("task")
        .unwrap()
        .subcommand_matches("run")
        .unwrap();
    assert_eq!(run.get_count("help"), 0);
    assert_eq!(run.get_one::<OsString>("store").unwrap(), "last");
    assert_eq!(run.get_one::<OsString>("config").unwrap(), "-config");
    assert_eq!(
        run.get_many::<OsString>("args")
            .unwrap()
            .cloned()
            .collect::<Vec<_>>(),
        args(&["dir", "echo ok", "--store=literal"])
    );
}

#[test]
fn integer_validation_preserves_base_zero_range_and_error_precedence() {
    for value in [
        "0",
        "+3",
        "-1",
        "077",
        "0xFF",
        "0X_FF",
        "0o77",
        "0b10",
        "1_000",
        "0_7",
        "9223372036854775807",
        "-9223372036854775808",
    ] {
        let flag = format!("--limit={value}");
        assert_eq!(
            selected(&["task", "history", &flag, "--help"]),
            Some(Request::Help("task history")),
            "{value}"
        );
    }
    for (value, problem) in [
        ("", "invalid syntax"),
        ("08", "invalid syntax"),
        ("1__0", "invalid syntax"),
        ("0x", "invalid syntax"),
        ("0x_", "invalid syntax"),
        ("_1", "invalid syntax"),
        (" 1", "invalid syntax"),
        ("9223372036854775808", "value out of range"),
        ("-9223372036854775809", "value out of range"),
        ("9223372036854775808x", "invalid syntax"),
        ("999999999999999999999a", "value out of range"),
        ("999999999999999999999_", "value out of range"),
    ] {
        let flag = format!("--tail={value}");
        let error = cli::help_request(&args(&["task", "log", &flag, "--help"])).unwrap_err();
        assert_eq!(
            error,
            format!("invalid argument {value:?} for \"--tail\" flag: strconv.ParseInt: parsing {value:?}: {problem}").as_bytes(),
            "{value}"
        );
    }
}

#[test]
fn operational_commands_keep_the_existing_native_or_fallback_parser() {
    for argv in [
        vec!["status"],
        vec!["allow", "directory"],
        vec!["deny"],
        vec!["dir", "status", "directory"],
        vec!["dir", "check"],
        vec!["task", "list"],
        vec!["task", "history", "--limit=20"],
        vec!["task", "history", "--limit=077", "directory"],
        vec!["task", "log", "id", "--follow"],
        vec!["crontab", "show"],
        vec!["crontab", "sync"],
        vec!["crontab", "uninstall"],
        vec!["hook", "bash"],
        vec!["hook", "export", "zsh"],
        vec!["completion", "fish"],
        vec!["--version"],
        vec!["exec", "dir", "--", "echo", "--help"],
        vec!["task", "run", "dir", "--", "echo", "--help"],
        vec!["__complete", "task", ""],
        vec!["__completeNoDesc", ""],
    ] {
        assert_eq!(selected(&argv), None, "{argv:?}");
    }
    // Native unit consumers keep their Count and OsString accessors unchanged.
    let matches = cli::command()
        .try_get_matches_from(["cron-person", "task", "history", "--limit", "20"])
        .unwrap();
    let task = matches.subcommand_matches("task").unwrap();
    assert_eq!(task.get_count("help"), 0);
    let history = task.subcommand_matches("history").unwrap();
    assert_eq!(history.get_one::<i64>("limit"), Some(&20));
    let matches = cli::command()
        .try_get_matches_from(["cron-person", "dir", "status", "directory"])
        .unwrap();
    let dir = matches.subcommand_matches("dir").unwrap();
    assert_eq!(dir.get_count("help"), 0);
    assert_eq!(
        dir.get_many::<OsString>("args")
            .unwrap()
            .cloned()
            .collect::<Vec<_>>(),
        args(&["status", "directory"])
    );
}

#[cfg(unix)]
#[test]
fn raw_argument_bytes_survive_unknown_flags_and_topic_selection() {
    use std::os::unix::ffi::OsStringExt;
    let flag = OsString::from_vec(b"--bad\xff".to_vec());
    assert_eq!(
        cli::help_request(&[flag, "--help".into()]).unwrap_err(),
        b"unknown flag: --bad\xff"
    );
    let topic = OsString::from_vec(b"a\xffb".to_vec());
    assert_eq!(
        cli::help_request(&["help".into(), topic.clone()]).unwrap(),
        Some(Request::UnknownTopic(vec![topic]))
    );
}

fn execute(
    binary: &Path,
    argv: &[String],
    agent: &str,
    fallback: Option<&Path>,
) -> io::Result<Output> {
    let mut command = Command::new(binary);
    command
        .args(argv)
        .env("AGENT", agent)
        .env("COLUMNS", "40")
        .env("LC_ALL", "C")
        .env("RUNEWIDTH_EASTASIAN", "0")
        .env_remove("RUST_ANYTHING_UNIT_HELP")
        .stdin(Stdio::null());
    if let Some(fallback) = fallback {
        std::fs::write(fallback, "")?;
        command.env("RUST_ANYTHING_FALLBACK_LOG", fallback);
    }
    command.output()
}

#[test]
#[ignore = "requires integrated Rust dispatch and current source-fingerprinted CRON_PERSON_GO_REFERENCE"]
fn current_go_native_help_flag_matrix() -> io::Result<()> {
    let go =
        PathBuf::from(std::env::var_os("CRON_PERSON_GO_REFERENCE").expect("current Go reference"));
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_cron-person"));
    let fixture = tempfile::tempdir()?;
    let fallback = fixture.path().join("fallback");
    let mut cases: Vec<Vec<String>> = Vec::new();
    for path in [
        "",
        "task",
        "task run",
        "task history",
        "task log",
        "exec",
        "dashboard",
        "completion bash",
    ] {
        for flags in [
            vec!["--help"],
            vec!["-h"],
            vec!["--help=false", "--help"],
            vec!["--help=bad"],
            vec!["-h=bad"],
            vec!["--help", "--bad"],
            vec!["--bad", "--help"],
            vec!["-hx"],
            vec!["-xh"],
            vec!["---help"],
            vec!["--=x"],
            vec!["--store"],
            vec!["--help", "--store=--bad"],
            vec!["--help", "--store", "--bad"],
            vec!["--help", "--version"],
            vec!["--help", "-v"],
        ] {
            cases.push(
                path.split_whitespace()
                    .chain(flags)
                    .map(str::to_owned)
                    .collect(),
            );
        }
    }
    for (path, name) in [
        ("task history", "limit"),
        ("task log", "tail"),
        ("dashboard", "port"),
    ] {
        for value in [
            "0",
            "+3",
            "-1",
            "077",
            "0xFF",
            "0o77",
            "0b10",
            "1_000",
            "0x_FF",
            "0_7",
            "08",
            "1__0",
            "0x",
            "9223372036854775808",
            "-9223372036854775809",
            "999999999999999999999a",
            " 1",
        ] {
            let mut argv: Vec<String> = path.split_whitespace().map(str::to_owned).collect();
            argv.extend([format!("--{name}={value}"), "--help".into()]);
            cases.push(argv);
        }
    }
    for value in [
        "1", "0", "true", "false", "TRUE", "FALSE", "True", "False", "t", "f", "T", "F", "yes", "",
        " true",
    ] {
        cases.push(vec![
            "task".into(),
            "log".into(),
            format!("--follow={value}"),
            "--help".into(),
        ]);
    }
    for argv in [
        vec![""],
        vec!["--", "unknown"],
        vec!["help", "--", "--help"],
        vec!["help", "task", "", "run"],
        vec!["statu"],
        vec!["complet"],
        vec!["skil"],
        vec!["h"],
        vec![
            "exec",
            "--trigger=other",
            "--run-id-file=/nowhere",
            "--help",
        ],
        vec!["task", "run", "--trigger=manual", "--help"],
    ] {
        cases.push(argv.into_iter().map(str::to_owned).collect());
    }
    assert_eq!(cases.len(), 204);
    for agent in ["0", "1"] {
        for argv in &cases {
            let expected = execute(&go, argv, agent, None)?;
            let actual = execute(&rust, argv, agent, Some(&fallback))?;
            assert_eq!(
                actual.status.code(),
                expected.status.code(),
                "{argv:?}, agent={agent}"
            );
            assert_eq!(
                actual.stdout, expected.stdout,
                "stdout {argv:?}, agent={agent}"
            );
            assert_eq!(
                actual.stderr, expected.stderr,
                "stderr {argv:?}, agent={agent}"
            );
            match std::fs::read(&fallback) {
                Ok(bytes) => assert!(bytes.is_empty(), "fallback for {argv:?}: {bytes:?}"),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}
