//! Source-level front-door contracts plus an opt-in executable comparison.
//! Operational passthrough tests parse arguments; they never execute a task.

#[path = "support/native.rs"]
mod native_support;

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
fn operational_commands_are_not_metadata_requests() {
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

fn operational(values: &[&str]) -> clap::ArgMatches {
    cli::operational_matches(&args(values))
        .expect("valid original arguments map to native matches")
        .expect("operational command")
}

#[test]
fn hook_export_identity_survives_flat_adapter_arguments() {
    for (argv, export) in [
        (vec!["hook", "export"], true),
        (vec!["hook", "export", "bash"], true),
        (vec!["hook", "--", "export"], false),
        (vec!["hook", "bash"], false),
    ] {
        let matches = operational(&argv);
        let hook = matches.subcommand_matches("hook").unwrap();
        assert_eq!(hook.get_flag("resolved-hook-export"), export, "{argv:?}");
    }
    assert!(cli::operational_matches(&args(&["hook", "--resolved-hook-export", "bash"])).is_err());
}

#[test]
fn operational_base_zero_integers_reach_typed_matches_at_every_flag_position() {
    for (value, expected) in [
        ("0", 0),
        ("+3", 3),
        ("-1", -1),
        ("077", 63),
        ("0xFF", 255),
        ("0X_FF", 255),
        ("0o77", 63),
        ("0b10", 2),
        ("1_000", 1000),
        ("0_7", 7),
        ("9223372036854775807", i64::MAX),
        ("-9223372036854775808", i64::MIN),
    ] {
        let flag = format!("--limit={value}");
        for argv in [
            vec!["--limit", value, "task", "history"],
            vec!["task", &flag, "history"],
            vec!["task", "history", "directory", &flag],
        ] {
            let matches = operational(&argv);
            let task = matches.subcommand_matches("task").unwrap();
            assert!(task.get_many::<OsString>("limit").is_none(), "{argv:?}");
            let history = task.subcommand_matches("history").unwrap();
            assert_eq!(history.get_one::<i64>("limit"), Some(&expected), "{argv:?}");
            assert_eq!(history.get_count("help"), 0);
        }
        let flag = format!("--tail={value}");
        let matches = operational(&["task", &flag, "log", "id"]);
        let log = matches
            .subcommand_matches("task")
            .unwrap()
            .subcommand_matches("log")
            .unwrap();
        assert_eq!(log.get_one::<i64>("tail"), Some(&expected));
    }
}

#[test]
fn operational_boolean_spellings_and_repeated_overrides_reach_typed_matches() {
    for (value, expected) in [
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
        for flag in [format!("--follow={value}"), format!("-f={value}")] {
            let matches = operational(&["task", &flag, "log", "id"]);
            let log = matches
                .subcommand_matches("task")
                .unwrap()
                .subcommand_matches("log")
                .unwrap();
            assert_eq!(log.get_one::<bool>("follow"), Some(&expected), "{flag}");
        }
    }
    let matches = operational(&[
        "task",
        "--follow=TRUE",
        "log",
        "id",
        "-ff=false",
        "--tail=01",
        "--tail=0x2",
    ]);
    let log = matches
        .subcommand_matches("task")
        .unwrap()
        .subcommand_matches("log")
        .unwrap();
    assert_eq!(log.get_one::<bool>("follow"), Some(&false));
    assert_eq!(log.get_one::<i64>("tail"), Some(&2));
}

#[test]
fn operational_globals_strings_and_flat_adapter_routes_preserve_native_accessors() {
    for (path, expected) in [
        (vec!["status"], vec![]),
        (vec!["task", "list"], vec!["list"]),
        (
            vec!["dir", "status", "directory"],
            vec!["status", "directory"],
        ),
        (vec!["dir", "check"], vec!["check"]),
        (vec!["allow", "directory"], vec!["directory"]),
        (vec!["deny"], vec![]),
        (vec!["crontab", "show"], vec!["show"]),
        (vec!["crontab", "sync"], vec!["sync"]),
        (vec!["crontab", "uninstall"], vec!["uninstall"]),
        (vec!["hook", "bash"], vec!["bash"]),
        (vec!["hook", "export", "zsh"], vec!["export", "zsh"]),
    ] {
        let mut argv = vec!["--store=first", "--config", "-config"];
        argv.extend(path);
        argv.extend(["--store", "", "--help=False", "--store=last"]);
        let matches = operational(&argv);
        let (_, leaf) = matches.subcommand().unwrap();
        assert_eq!(
            leaf.get_one::<OsString>("store").unwrap(),
            "last",
            "{argv:?}"
        );
        assert_eq!(leaf.get_one::<OsString>("config").unwrap(), "-config");
        assert_eq!(leaf.get_count("help"), 0);
        assert_eq!(
            leaf.get_many::<OsString>("args")
                .into_iter()
                .flatten()
                .cloned()
                .collect::<Vec<_>>(),
            args(&expected),
            "{argv:?}"
        );
    }
    let matches = operational(&[
        "task",
        "--task",
        "--tail",
        "history",
        "--task=",
        "--limit=01",
    ]);
    let history = matches
        .subcommand_matches("task")
        .unwrap()
        .subcommand_matches("history")
        .unwrap();
    assert_eq!(history.get_one::<OsString>("task").unwrap(), "");
    assert_eq!(history.get_one::<i64>("limit"), Some(&1));
}

#[test]
fn operational_double_dash_and_raw_command_tail_remain_literal() {
    for path in [vec!["exec"], vec!["task", "run"]] {
        let mut argv = path;
        argv.extend([
            "directory",
            "echo",
            "--store=effective",
            "--",
            "--help",
            "--store=literal",
            "",
            "-f",
        ]);
        let matches = operational(&argv);
        let (name, mut leaf) = matches.subcommand().unwrap();
        if name == "task" {
            leaf = leaf.subcommand_matches("run").unwrap();
        }
        assert_eq!(leaf.get_one::<OsString>("store").unwrap(), "effective");
        assert_eq!(
            leaf.get_many::<OsString>("args")
                .unwrap()
                .cloned()
                .collect::<Vec<_>>(),
            args(&["directory", "echo", "--help", "--store=literal", "", "-f"])
        );
    }
    let matches = operational(&[
        "exec",
        "--trigger=cron",
        "directory",
        "--run-id-file",
        "-id",
        "echo",
        "--trigger=manual",
    ]);
    let exec = matches.subcommand_matches("exec").unwrap();
    assert_eq!(exec.get_one::<OsString>("trigger").unwrap(), "manual");
    assert_eq!(exec.get_one::<OsString>("run-id-file").unwrap(), "-id");
    for (path, positional) in [("history", "dir"), ("log", "id")] {
        let matches = operational(&["task", path, "--", "--follow=TRUE"]);
        let leaf = matches
            .subcommand_matches("task")
            .unwrap()
            .subcommand_matches(path)
            .unwrap();
        assert_eq!(
            leaf.get_one::<OsString>(positional).unwrap(),
            "--follow=TRUE"
        );
    }
}

#[test]
fn operational_errors_share_metadata_diagnostics_and_reject_invalid_earlier_values() {
    for argv in [
        vec!["task", "history", "--limit=08", "--limit=1"],
        vec!["task", "log", "id", "--follow=bad", "--follow=false"],
        vec!["exec", "--trigger"],
        vec!["task", "run", "dir"],
        vec!["status", "--bad"],
        vec!["task", "history", "one", "two"],
        vec!["dir", "list"],
    ] {
        let argv = args(&argv);
        assert_eq!(
            cli::operational_matches(&argv).unwrap_err(),
            cli::help_request(&argv).unwrap_err(),
            "{argv:?}"
        );
    }
    for argv in [
        vec![],
        vec!["skill"],
        vec!["task"],
        vec!["status", "--help"],
        vec!["--version"],
        vec!["__complete", "task", ""],
        vec!["__completeNoDesc", ""],
    ] {
        assert!(
            cli::operational_matches(&args(&argv)).unwrap().is_none(),
            "{argv:?}"
        );
    }
}

#[test]
fn operational_explicit_unported_flags_use_shared_metadata_types() {
    let matches = operational(&["--port=0x1f90", "dashboard"]);
    assert_eq!(
        matches
            .subcommand_matches("dashboard")
            .unwrap()
            .get_one::<i64>("port"),
        Some(&8080)
    );
    let matches = operational(&["completion", "--no-descriptions=TRUE", "fish"]);
    let completion = matches.subcommand_matches("completion").unwrap();
    assert_eq!(completion.get_one::<bool>("no-descriptions"), Some(&true));
    assert_eq!(
        completion
            .get_many::<OsString>("args")
            .unwrap()
            .cloned()
            .collect::<Vec<_>>(),
        args(&["fish"])
    );
}

#[test]
fn completion_validation_retains_changed_false_flags_and_last_values() {
    let parsed = cli::completion_validation(
        "",
        &args(&[
            "--help=false",
            "--version=0",
            "--store=one",
            "--store=two",
            "word",
        ]),
    )
    .unwrap();
    assert!(!parsed.help);
    assert!(!parsed.version);
    assert_eq!(parsed.changed, ["help", "version", "store"]);
    assert_eq!(parsed.positionals, args(&["word"]));
    let parsed = cli::completion_validation(
        "completion fish",
        &args(&["--no-descriptions=TRUE", "--no-descriptions=False"]),
    )
    .unwrap();
    assert!(!parsed.no_descriptions);
    assert_eq!(parsed.changed, ["no-descriptions"]);
    assert!(cli::completion_validation("task history", &args(&["--limit=08"])).is_err());
}

#[cfg(unix)]
#[test]
fn operational_non_utf8_option_values_and_tail_survive_normalization() {
    use std::os::unix::ffi::OsStringExt;
    let store = OsString::from_vec(b"--store=store-\xff".to_vec());
    let trigger = OsString::from_vec(b"--trigger=manual-\xfe".to_vec());
    let tail = OsString::from_vec(b"tail-\xfd".to_vec());
    let argv = vec![
        store,
        "exec".into(),
        "dir".into(),
        trigger,
        "--".into(),
        tail.clone(),
    ];
    let matches = cli::operational_matches(&argv).unwrap().unwrap();
    let exec = matches.subcommand_matches("exec").unwrap();
    assert_eq!(
        exec.get_one::<OsString>("store")
            .unwrap()
            .as_encoded_bytes(),
        b"store-\xff"
    );
    assert_eq!(
        exec.get_one::<OsString>("trigger")
            .unwrap()
            .as_encoded_bytes(),
        b"manual-\xfe"
    );
    assert_eq!(
        exec.get_many::<OsString>("args")
            .unwrap()
            .cloned()
            .collect::<Vec<_>>(),
        vec!["dir".into(), tail]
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
        native_support::forbid_fallback(&mut command, fallback);
    }
    command.output()
}

#[test]
#[ignore = "requires integrated Rust dispatch and current source-fingerprinted CRON_PERSON_TEST_GO_REFERENCE"]
fn current_go_native_help_flag_matrix() -> io::Result<()> {
    let go = native_support::reference();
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
            assert!(
                native_support::receipt_is_empty(&fallback)?,
                "fallback for {argv:?}"
            );
        }
    }
    Ok(())
}

fn operational_matrix(id: &str) -> Vec<Vec<OsString>> {
    let mut cases = Vec::new();
    for value in [
        "0",
        "+1",
        "-1",
        "01",
        "0x1",
        "0X_1",
        "0o1",
        "0b1",
        "1_0",
        "0_1",
        "9223372036854775807",
        "-9223372036854775808",
    ] {
        let flag = format!("--limit={value}");
        cases.push(args(&["task", "history", &flag]));
        cases.push(args(&["task", &flag, "history"]));
    }
    for value in [
        "1", "t", "T", "TRUE", "true", "True", "0", "f", "F", "FALSE", "false", "False",
    ] {
        cases.push(args(&[
            "task",
            "log",
            id,
            &format!("--follow={value}"),
            "--tail=01",
        ]));
        cases.push(args(&[
            "task",
            &format!("-f={value}"),
            "log",
            id,
            "--tail=0x1",
        ]));
    }
    for argv in [
        vec!["task", "history", "--limit=1", "--limit=02"],
        vec!["task", "--limit=1", "history", "--limit=0x2"],
        vec!["task", "history", "--task=wrong", "--task=task"],
        vec!["task", "--task=task", "history"],
        vec!["task", "log", id, "-ff=false", "--tail=0b1"],
        vec!["task", "--tail=01", "log", id],
        vec!["task", "history", "--help=false"],
        vec!["--help=false", "task", "history"],
        vec!["status", "--help=0"],
        vec!["task", "list", "--help=False"],
        vec!["dir", "list", "--help=F"],
        vec!["hook", "bash", "--help=false"],
        vec!["hook", "export", "bash", "--help=false"],
        vec!["task", "history", "--", "--limit=1"],
        vec!["task", "log", "--", "--follow=true"],
        vec!["task", "history", "--task=--tail", "--limit=01"],
        vec!["task", "history", "--task", "--tail", "--limit=01"],
        vec!["task", "history", "--limit=bad", "--limit=1"],
        vec!["task", "log", id, "--follow=bad", "--follow=false"],
        vec!["task", "history", "--limit=08"],
    ] {
        cases.push(args(&argv));
    }
    assert_eq!(cases.len(), 68);
    cases
}

#[test]
#[ignore = "requires integrated operational_matches front door and source-fingerprinted CRON_PERSON_TEST_GO_REFERENCE"]
fn current_go_native_operational_parser_matrix() -> io::Result<()> {
    use std::fs;

    let go = native_support::reference();
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_cron-person"));
    let fixture = tempfile::Builder::new()
        .prefix("operational-parser-")
        .tempdir()?;
    let home = fixture.path().join("home");
    fs::create_dir(&home)?;
    fs::write(home.join(".cronrc"), "# boundary\n")?;
    let store = fixture.path().join("allowed.json");
    fs::write(&store, "[]\n")?;
    let config = fixture.path().join("config.json");
    fs::write(&config, "{}\n")?;
    let fallback = fixture.path().join("fallback");
    let id = "20200101T000000.000000Z-first";
    for (day, suffix) in [(1, "first"), (2, "second")] {
        let run_id = format!("2020010{day}T000000.000000Z-{suffix}");
        let directory = fixture.path().join("runs").join("task").join(&run_id);
        fs::create_dir_all(&directory)?;
        fs::write(
            directory.join("meta.json"),
            serde_json::to_vec(&serde_json::json!({
                "id":run_id, "task_id":"task", "dir":home, "command":"echo parser",
                "trigger":"manual", "status":"succeeded", "exit_code":0,
                "started_at":format!("2020-01-0{day}T00:00:00Z"),
                "finished_at":format!("2020-01-0{day}T00:00:01Z"),
            }))?,
        )?;
        fs::write(
            directory.join("output.log"),
            b"[out] first\n[err] raw-\xff\r\n[out] last\n",
        )?;
    }
    fs::write(
        fixture.path().join("runs/task/task.json"),
        serde_json::to_vec(&serde_json::json!({"dir":home,"command":"echo parser"}))?,
    )?;
    let mut cases = operational_matrix(id);
    // Explicit overrides straddle command discovery boundaries and replace the
    // injected globals; each final path remains confined to this fixture.
    for argv in [
        vec![
            OsString::from("--limit=01"),
            "task".into(),
            "history".into(),
        ],
        vec![
            "--store=discard".into(),
            "task".into(),
            "--store".into(),
            store.clone().into_os_string(),
            "history".into(),
        ],
        vec![
            "task".into(),
            "--config=discard".into(),
            "history".into(),
            "--config".into(),
            config.clone().into_os_string(),
        ],
        vec![
            "task".into(),
            "--limit=1".into(),
            "history".into(),
            home.clone().into_os_string(),
            "--limit=02".into(),
        ],
    ] {
        cases.push(argv);
    }
    assert_eq!(cases.len(), 72);
    for agent in ["0", "1"] {
        for argv in &cases {
            let mut results = Vec::new();
            for binary in [&go, &rust] {
                fs::write(&fallback, "")?;
                let mut command = Command::new(binary);
                native_support::forbid_fallback(&mut command, &fallback);
                let result = command
                    .arg("--store")
                    .arg(&store)
                    .arg("--config")
                    .arg(&config)
                    .args(argv)
                    .current_dir(&home)
                    .env("HOME", &home)
                    .env("AGENT", agent)
                    .env("TZ", "UTC")
                    .env("LC_ALL", "C")
                    .env("RUST_ANYTHING_FALLBACK_LOG", &fallback)
                    .env_remove("RUST_ANYTHING_UNIT_HELP")
                    .env_remove("RUST_ANYTHING_UNIT_HISTORY")
                    .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
                    .env_remove("RUST_ANYTHING_UNIT_HOOK")
                    .env_remove("RUST_ANYTHING_UNIT_STORE")
                    .env_remove("CRON_PERSON_TEST_AS_CLI")
                    .stdin(Stdio::null())
                    .output()?;
                results.push(result);
            }
            assert_eq!(
                results[0].status.code(),
                results[1].status.code(),
                "{argv:?}, agent={agent}"
            );
            assert_eq!(
                results[0].stdout, results[1].stdout,
                "stdout {argv:?}, agent={agent}"
            );
            assert_eq!(
                results[0].stderr, results[1].stderr,
                "stderr {argv:?}, agent={agent}"
            );
            assert!(
                native_support::receipt_is_empty(&fallback)?,
                "operational parser fallback {argv:?}, agent={agent}"
            );
        }
    }
    Ok(())
}
