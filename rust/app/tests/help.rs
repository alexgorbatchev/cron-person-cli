//! Help renderer tests and opt-in comparisons against a current Go executable.
//! The reference must be built from the compared source, not a historical UI
//! capture. These tests never use recorded output to implement the renderer.

// This isolated renderer target does not link the binary's completion consumer.
#[expect(
    dead_code,
    reason = "completion consumers are not linked into this isolated renderer test"
)]
#[path = "../src/help.rs"]
mod help;

use std::{
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use help::{Options, Request};
use unicode_width::UnicodeWidthStr;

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
];

fn options(agent: bool, width: usize) -> Options {
    Options {
        agent,
        width,
        east_asian: false,
    }
}

fn screen(path: &'static str, options: Options) -> String {
    String::from_utf8(help::render(&Request::Help(path), options).stdout)
        .expect("help metadata is UTF-8")
}

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(|value| OsString::from(*value)).collect()
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .filter(|word| !word.chars().all(|ch| "│├╰─".contains(ch)))
        .collect()
}

#[test]
fn every_screen_preserves_words_and_terminal_width() {
    for path in PATHS {
        let unwrapped = screen(path, options(false, 0));
        assert!(!unwrapped.is_empty(), "missing help: {path}");
        assert!(unwrapped.ends_with('\n'), "missing final newline: {path}");
        for width in [20, 40, 80] {
            let wrapped = screen(path, options(false, width));
            assert_eq!(words(&wrapped), words(&unwrapped), "{path}, width {width}");
            for line in wrapped.lines() {
                assert!(
                    line.width() <= width || words(line).len() <= 1,
                    "{path}, width {width}: {line:?}"
                );
                assert!(!line.ends_with(' '), "trailing padding: {line:?}");
            }
        }
    }
}

#[test]
fn core_help_stays_unwrapped_when_unsized_and_agents_ignore_width() {
    for path in PATHS {
        let agent = screen(path, options(true, 0));
        assert!(agent.starts_with("ALERT: Agents must read `AGENT=1 cron-person skill`"));
        for width in [1, 20, 40, 80, 1000] {
            assert_eq!(screen(path, options(true, width)), agent, "{path}");
        }
    }
    // Completion descriptions contain literal tabs. Sized output expands those
    // tabs even if no word needs wrapping, so they are deliberately not here.
    for path in ["", "exec", "task", "crontab sync", "dir status"] {
        assert_eq!(
            screen(path, options(false, 0)),
            screen(path, options(false, 1000))
        );
    }
}

#[test]
fn hierarchy_uses_tree_rails_and_the_correct_catalog() {
    let root = screen("", options(false, 0));
    assert!(root.contains("├─ crontab"));
    assert!(root.contains("│  ╰─ uninstall"));
    assert!(root.contains("╰─ task"));
    assert!(root.contains("   ╰─ run <dir> <command...>"));
    assert!(root.contains("├─ allow [path]"));
    assert!(!root.contains("├─ completion"));
    assert!(!root.contains("├─ skill"));
    assert!(!root.contains("├─ help"));
    assert!(!root.contains("╰─ export"));

    let agent = screen("", options(true, 20));
    assert!(agent.contains("  - completion: Generate the autocompletion script"));
    assert!(agent.contains("    - bash: Generate the autocompletion script for bash"));
    assert!(agent.contains("  - skill: Print how to install the agent skill"));
    assert!(!agent.contains("  - help:"));
    assert!(!agent.contains("    - export:"));
    // Catalog summaries intentionally differ from human command descriptions.
    assert!(agent.contains("  - allow [path]: Authorize .cronrc in directory\n"));
    assert!(root.contains("Authorize .cronrc in the specified directory"));

    // Hiding the generated root entry does not hide its own shell children
    // when completion is explicitly selected.
    let completion = screen("completion", options(false, 0));
    assert!(completion.contains("cron-person completion [flags] [command]"));
    assert!(completion.contains("├─ bash"));
    assert!(completion.contains("╰─ zsh"));
}

#[test]
fn flags_preserve_scope_defaults_and_hidden_execution_arguments() {
    let root = screen("", options(false, 0));
    assert!(root.contains("  -h, --help"));
    assert!(root.contains("  -v, --version"));
    assert!(!root.contains("Global Flags:"));

    let history = screen("task history", options(true, 0));
    let names: Vec<_> = history
        .lines()
        .filter(|line| line.starts_with("  --") || line.starts_with("  -h,"))
        .map(|line| line.split(':').next().expect("flag separator"))
        .collect();
    assert_eq!(
        names,
        [
            "  --config string",
            "  -h, --help bool",
            "  --limit int",
            "  --store string",
            "  --task string"
        ]
    );
    assert!(
        history.contains(
            "--limit int: Maximum number of runs to show (0 shows all) (default: \"20\")"
        )
    );
    assert!(!history.contains("--version"));
    assert!(!screen("task log", options(true, 0)).contains("default: \"0\""));
    assert!(screen("dashboard", options(false, 0)).contains("(default 8080)"));

    for agent in [false, true] {
        let exec = screen("exec", options(agent, 0));
        for hidden in ["--trigger", "--run-id-file"] {
            assert!(!exec.contains(hidden), "hidden flag exposed: {hidden}");
        }
    }
    let bash = screen("completion bash", options(false, 0));
    assert!(bash.contains("Usage:\n  cron-person completion bash\n"));
    assert!(!bash.contains("cron-person completion bash [flags]"));
    assert!(bash.contains("--no-descriptions"));
}

#[test]
fn selection_preserves_help_precedence_and_explicit_hidden_targets() {
    for path in ["", "dir", "crontab", "task", "completion"] {
        assert_eq!(help::select(path, false, &[]), Some(Request::Help(path)));
    }
    assert_eq!(help::select("skill", false, &[]), Some(Request::Skill));
    assert_eq!(help::select("skill", false, &args(&["extra"])), None);
    assert_eq!(help::select("task run", false, &[]), None);
    assert_eq!(help::select("missing", true, &[]), None);
    assert_eq!(
        help::select("task run", true, &args(&["extra"])),
        Some(Request::Help("task run"))
    );
    assert_eq!(help::select("help", false, &[]), Some(Request::Help("")));
    for (topics, target) in [
        (vec!["task"], "task"),
        (vec!["task", "missing"], "task"),
        (vec!["task", "run", "missing"], "task run"),
        (vec!["hook", "export"], "hook export"),
        (vec!["completion", "bash"], "completion bash"),
        (vec!["help"], "help"),
        (vec!["skill"], "skill"),
    ] {
        assert_eq!(
            help::select("help", false, &args(&topics)),
            Some(Request::Help(target))
        );
    }
    assert_eq!(
        help::select("help", true, &args(&["task"])),
        Some(Request::Help("help"))
    );
    let unknown = args(&["missing", "another"]);
    assert_eq!(
        help::select("help", false, &unknown),
        Some(Request::UnknownTopic(unknown))
    );
    for (topics, target) in [
        (vec![""], ""),
        (vec!["task", "", "run"], "task run"),
        (vec!["--help"], ""),
        (vec!["--store", "/nowhere", "task"], "task"),
    ] {
        assert_eq!(
            help::select("help", false, &args(&topics)),
            Some(Request::Help(target))
        );
    }
    assert_eq!(
        help::select("", false, &args(&["after-dash"])),
        Some(Request::Help(""))
    );
    let resolved = help::resolve_command(&args(&["task", "--help", "run"]));
    assert_eq!(resolved.path, "task");
    assert_eq!(resolved.args, args(&["--help", "run"]));
    assert!(resolved.unknown_root.is_none());
    assert!(help::root_suggestion_names().any(|name| name == "completion"));
    assert!(help::root_suggestion_names().any(|name| name == "skill"));
    assert!(!help::root_suggestion_names().any(|name| name == "help"));
}

#[test]
fn unknown_topic_uses_go_quoting_and_root_usage_without_initialized_flags() {
    for (topic, quoted) in [
        ("missing", "`missing`"),
        ("a b", "`a b`"),
        ("☃", "`☃`"),
        ("a\tb", "`a\tb`"),
        ("\u{0085}", "`\u{0085}`"),
        ("a`b", "\"a`b\""),
        ("a\nb", "\"a\\nb\""),
        ("\u{feff}", "\"\\ufeff\""),
    ] {
        let output = help::render(&Request::UnknownTopic(args(&[topic])), options(false, 0));
        let text = String::from_utf8(output.stdout).expect("UTF-8 help");
        assert!(
            text.starts_with(&format!("Unknown help topic [{quoted}]\nUsage:\n")),
            "{text}"
        );
        assert!(!text.contains("-h, --help"));
        assert!(!text.contains("--version"));
        assert!(text.contains("--config string"));
        assert!(text.contains("--store string"));
    }
}

#[cfg(unix)]
#[test]
fn invalid_utf8_unknown_topic_is_quoted_without_loss() {
    use std::os::unix::ffi::OsStringExt;

    let request = Request::UnknownTopic(vec![OsString::from_vec(vec![b'a', 0xff, b'b'])]);
    let text =
        String::from_utf8(help::render(&request, options(false, 0)).stdout).expect("quoted UTF-8");
    assert!(text.starts_with("Unknown help topic [\"a\\xffb\"]\n"));
}

#[test]
fn wrapping_preserves_spaces_long_words_tabs_and_unicode_cells() {
    assert_eq!(
        help::wrap_prose("  one  two   three", options(false, 12)),
        "  one  two\n  three"
    );
    assert_eq!(
        help::wrap_prose("a supercalifragilistic b", options(false, 5)),
        "a\nsupercalifragilistic\nb"
    );
    assert_eq!(
        help::wrap_prose("\tone two", options(false, 12)),
        "        one\n        two"
    );
    assert_eq!(help::wrap_prose("x\t y", options(false, 0)), "x\t y");
    assert_eq!(help::wrap_prose(" 界界 x", options(false, 6)), " 界界\n x");
    assert_eq!(
        help::wrap_prose("e\u{0301} e\u{0301} e\u{0301}", options(false, 3)),
        "e\u{0301} e\u{0301}\ne\u{0301}"
    );
    assert_eq!(help::wrap_prose("🦀 x", options(false, 3)), "🦀\nx");
    assert_eq!(help::wrap_prose("· ·", options(false, 3)), "· ·");
    let cjk = Options {
        east_asian: true,
        ..options(false, 3)
    };
    assert_eq!(help::wrap_prose("· ·", cjk), "·\n·");
}

#[test]
fn width_priority_and_locale_policy_match_the_original() {
    assert!(Options::detect(true).agent);
    assert_eq!(
        help::terminal_width(Some("+40"), || panic!("COLUMNS wins")),
        40
    );
    for columns in [
        None,
        Some(""),
        Some("0"),
        Some("-1"),
        Some(" 40"),
        Some("40 "),
        Some("forty"),
        Some("999999999999999999999999999999"),
    ] {
        assert_eq!(help::terminal_width(columns, || Some(72)), 72);
        assert_eq!(help::terminal_width(columns, || None), 0);
    }
    for locale in [
        "",
        "C",
        "C.UTF-8",
        "C-UTF-8",
        "POSIX",
        "en_US.UTF-8",
        "ja_JP.UTF-8@cjk_narrow",
        "zh_CN.utf8@cjk_narrow",
        "C.utf8",
    ] {
        assert!(!help::locale_east_asian(locale), "{locale}");
    }
    for locale in [
        "ja_JP.UTF-8",
        "ko_KR.utf8",
        "zh_CN.UTF-8",
        "ja.UTF-8@calendar=japanese",
        "eucjp",
        "EUCkr",
        "big5",
        "gb2312",
    ] {
        assert!(help::locale_east_asian(locale), "{locale}");
    }
}

struct FailingWriter {
    limit: usize,
    bytes: Vec<u8>,
}

impl Write for FailingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.bytes.len() == self.limit {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "closed help stream",
            ));
        }
        let count = bytes.len().min(self.limit - self.bytes.len());
        self.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn help_and_skill_propagate_real_partial_writer_failures() {
    for request in [Request::Help(""), Request::Skill] {
        let expected = help::render(&request, options(false, 40)).stdout;
        for limit in [0, 17] {
            let mut writer = FailingWriter {
                limit,
                bytes: Vec::new(),
            };
            let error =
                help::write(&request, options(false, 40), &mut writer).expect_err("closed stream");
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            assert_eq!(writer.bytes, expected[..limit]);
        }
        let mut bytes = Vec::new();
        help::write(&request, options(false, 40), &mut bytes).expect("writable output");
        assert_eq!(bytes, expected);
    }
    assert_eq!(
        help::render(&Request::Skill, options(true, 1)).stdout,
        help::SKILL.as_bytes()
    );
    assert!(!help::SKILL.contains("ALERT:"));
    assert!(
        help::SKILL.contains("npx skills add alexgorbatchev/cron-person-cli --skill cron-person")
    );
}

fn reference() -> PathBuf {
    std::env::var_os("CRON_PERSON_GO_REFERENCE")
        .map(PathBuf::from)
        .expect("set CRON_PERSON_GO_REFERENCE to a current, source-fingerprinted Go binary")
}

fn invocation(binary: &Path, args: &[&str], agent: &str, columns: &str, cjk: bool) -> Command {
    let mut command = Command::new(binary);
    command
        .args(args)
        .env("AGENT", agent)
        .env("COLUMNS", columns)
        .env("LC_ALL", "C")
        .env("RUNEWIDTH_EASTASIAN", if cjk { "1" } else { "0" })
        .env_remove("RUST_ANYTHING_UNIT_HELP")
        .stdin(Stdio::null());
    command
}

fn run(binary: &Path, args: &[&str], agent: &str, columns: &str, cjk: bool) -> Output {
    invocation(binary, args, agent, columns, cjk)
        .output()
        .expect("execute and reap help process")
}

fn run_native(binary: &Path, args: &[&str], agent: &str, columns: &str, log: &Path) -> Output {
    let output = invocation(binary, args, agent, columns, false)
        .env("RUST_ANYTHING_FALLBACK_LOG", log)
        .output()
        .expect("execute and reap native help process");
    match std::fs::read(log) {
        Ok(bytes) => assert!(bytes.is_empty(), "Go fallback for {args:?}: {bytes:?}"),
        // A fully lifted application need not create a fallback log at all.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => panic!("read help fallback log: {error}"),
    }
    output
}

#[cfg(unix)]
fn terminal_help(binary: &Path, width: u16, agent: &str, log: &Path) -> io::Result<Output> {
    use std::{
        fs::File,
        io::{Read, Seek, SeekFrom},
        os::fd::{AsRawFd, FromRawFd},
        thread,
        time::{Duration, Instant},
    };

    struct OwnedChild(std::process::Child);
    impl OwnedChild {
        fn stop(&mut self) -> io::Result<()> {
            if self.0.try_wait()?.is_some() {
                return Ok(());
            }
            let killed = self.0.kill();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if self.0.try_wait()?.is_some() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("help child did not reap after kill: {killed:?}"),
                    ));
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    impl Drop for OwnedChild {
        fn drop(&mut self) {
            if let Err(error) = self.stop() {
                eprintln!("owned help child cleanup failed: {error}");
            }
        }
    }

    let mut master = -1;
    let mut slave = -1;
    let mut dimensions = libc::winsize {
        ws_row: 24,
        ws_col: width,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: openpty initializes both descriptors on success; all optional
    // pointers are null except the valid dimensions value retained for the call.
    if unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::addr_of_mut!(dimensions),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful openpty call returned two independently owned fds.
    let (mut master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    // SAFETY: master is live; F_GETFL takes no third argument and F_SETFL takes
    // the retrieved flags combined with O_NONBLOCK.
    let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
    if flags == -1
        || unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1
    {
        return Err(io::Error::last_os_error());
    }
    let mut stderr = tempfile::tempfile()?;
    let mut command = invocation(binary, &["--help"], agent, "", false);
    command
        .env_remove("COLUMNS")
        .env("RUST_ANYTHING_FALLBACK_LOG", log)
        .stdout(Stdio::from(slave))
        .stderr(stderr.try_clone()?);
    let mut child = OwnedChild(command.spawn()?);
    drop(command);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stdout = Vec::new();
    let result = (|| {
        let mut status = None;
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "help did not finish",
                ));
            }
            let mut bytes = [0; 4096];
            let closed = match master.read(&mut bytes) {
                Ok(count) if count > 0 => {
                    stdout.extend_from_slice(&bytes[..count]);
                    if stdout.len() > 1_000_000 {
                        return Err(io::Error::other("help exceeded the bounded PTY capture"));
                    }
                    continue;
                }
                Ok(_) => true,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => false,
                // A PTY master reports the last slave's close as EIO on Linux.
                Err(error) if error.raw_os_error() == Some(libc::EIO) => true,
                Err(error) => return Err(error),
            };
            if status.is_none() {
                status = child.0.try_wait()?;
            }
            if closed && let Some(status) = status {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(10));
        }
    })();
    child.stop()?;
    let status = result?;
    let mut errors = Vec::new();
    stderr.seek(SeekFrom::Start(0))?;
    stderr.read_to_end(&mut errors)?;
    Ok(Output {
        status,
        stdout,
        stderr: errors,
    })
}

#[cfg(unix)]
#[test]
#[ignore = "requires a source-fingerprinted current Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_help_uses_the_actual_terminal_when_columns_is_unset() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let fallback = root.path().join("fallback.log");
    for agent in ["0", "1"] {
        let mut screens = Vec::new();
        for width in [40, 80] {
            let old = terminal_help(&reference(), width, agent, &fallback)?;
            let new = terminal_help(
                Path::new(env!("CARGO_BIN_EXE_cron-person")),
                width,
                agent,
                &fallback,
            )?;
            assert!(old.status.success() && new.status.success());
            assert!(old.stderr.is_empty() && new.stderr.is_empty());
            assert_eq!(
                old.stdout, new.stdout,
                "terminal width {width}, agent={agent}"
            );
            assert!(!new.stdout.is_empty());
            screens.push(new.stdout);
        }
        if agent == "1" {
            assert_eq!(
                screens[0], screens[1],
                "agent help must ignore terminal width"
            );
        } else {
            assert_ne!(
                screens[0], screens[1],
                "human help must use the terminal width"
            );
        }
    }
    match std::fs::read(&fallback) {
        Ok(bytes) => assert!(bytes.is_empty(), "help fell back to Go"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

#[test]
#[ignore = "requires a source-fingerprinted current Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_renderer_matrix() {
    let go = reference();
    for path in PATHS {
        let mut args: Vec<_> = path.split_whitespace().collect();
        args.push("--help");
        for (agent, width, cjk) in [
            (false, 0, false),
            (false, 20, false),
            (false, 40, false),
            (false, 80, false),
            (true, 40, false),
            (false, 40, true),
        ] {
            let expected = run(
                &go,
                &args,
                if agent { "1" } else { "0" },
                &width.to_string(),
                cjk,
            );
            assert!(expected.status.success(), "Go help {args:?}: {expected:?}");
            assert!(
                expected.stderr.is_empty(),
                "{args:?}: {:?}",
                expected.stderr
            );
            let actual = help::render(
                &Request::Help(path),
                Options {
                    agent,
                    width,
                    east_asian: cjk,
                },
            );
            assert_eq!(
                actual.stdout, expected.stdout,
                "{path}, agent={agent}, width={width}, cjk={cjk}"
            );
        }
    }
    for (positionals, agent) in [
        (&["missing"][..], false),
        (&["a`b"][..], false),
        (&["a\nb"][..], true),
        (&["missing", "another"][..], true),
    ] {
        let request = Request::UnknownTopic(args(positionals));
        let expected = run(
            &go,
            &[&["help"][..], positionals].concat(),
            if agent { "1" } else { "0" },
            "40",
            false,
        );
        assert!(expected.status.success());
        assert!(expected.stderr.is_empty());
        assert_eq!(
            help::render(&request, options(agent, 40)).stdout,
            expected.stdout
        );
    }
    let expected = run(&go, &["skill"], "1", "1", false);
    assert!(expected.status.success());
    assert!(expected.stderr.is_empty());
    assert_eq!(expected.stdout, help::SKILL.as_bytes());
}

#[test]
#[ignore = "requires integrated Rust dispatch and a current Go binary via CRON_PERSON_GO_REFERENCE"]
fn current_go_native_cli_selection_matrix() {
    let go = reference();
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_cron-person"));
    let fixture = tempfile::tempdir().expect("isolated fallback audit directory");
    let fallback = fixture.path().join("help-fallback.log");
    let cases: &[&[&str]] = &[
        &[],
        &["dir"],
        &["task"],
        &["crontab"],
        &["completion"],
        &["help"],
        &["help", "task"],
        &["help", "task", "missing"],
        &["help", "missing"],
        &["help", "missing", "another"],
        &["help", "hook", "export"],
        &["help", "help"],
        &["help", "completion", "bash"],
        &["skill"],
        &["skill", "extra"],
        &["unknown"],
        &["--help", "unknown"],
        &["task", "unknown"],
        &["task", "unknown", "--help"],
        &["-h"],
        &["--help=false"],
        &["--help=true"],
        &["help", "task", "--help"],
        &["help", "task", "--store", "/nowhere"],
        &["task", "--help", "run"],
        &["--help", "--bad"],
        &["--bad", "--help"],
        &["--", "--help"],
        &["skill", "--help=false"],
        &["help", "☃"],
        &["help", "a b"],
        &["help", "a`b"],
        &["help", "a\nb"],
    ];
    for agent in ["0", "1", "true", "yes"] {
        for args in cases {
            let expected = run(&go, args, agent, "40", false);
            let actual = run_native(&rust, args, agent, "40", &fallback);
            assert_eq!(
                actual.status.code(),
                expected.status.code(),
                "{args:?}, agent={agent}"
            );
            assert_eq!(
                actual.stdout, expected.stdout,
                "stdout {args:?}, agent={agent}"
            );
            assert_eq!(
                actual.stderr, expected.stderr,
                "stderr {args:?}, agent={agent}"
            );
        }
    }
    for path in PATHS {
        let mut args: Vec<_> = path.split_whitespace().collect();
        args.push("--help");
        for agent in ["0", "1"] {
            for columns in ["", "20", "40", "80", "+40", "invalid", "0", "-1", " 40"] {
                let expected = run(&go, &args, agent, columns, false);
                let actual = run_native(&rust, &args, agent, columns, &fallback);
                assert_eq!(
                    actual.status.code(),
                    expected.status.code(),
                    "{args:?}, {agent}, {columns}"
                );
                assert_eq!(
                    actual.stdout, expected.stdout,
                    "stdout {args:?}, {agent}, {columns}"
                );
                assert_eq!(
                    actual.stderr, expected.stderr,
                    "stderr {args:?}, {agent}, {columns}"
                );
            }
        }
    }
}
