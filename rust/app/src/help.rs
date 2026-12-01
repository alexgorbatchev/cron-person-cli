//! Native help metadata, command discovery and rendering. Selection consumes
//! parsed metadata; the CLI front door remains responsible for flag errors.
//!
//! Rendering is translated and adapted from cobra-help-tree v4.0.0:
//! help.go, tree.go, width.go, column.go and agent.go.
//! MIT License, Copyright (c) 2026 Alex Gorbatchev.
//! Locale detection is adapted from go-runewidth v0.0.30 runewidth_posix.go.
//! MIT License, Copyright (c) 2016 Yasuhiro Matsumoto.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.
//!
//! Generated completion/help prose and command discovery are adapted from Cobra
//! v1.10.2 command.go and completions.go, Copyright 2013-2023 The Cobra Authors,
//! Apache-2.0. Changes: translated command metadata, lookup and formatting to
//! Rust, retaining the text and late help-flag initialization order.
//! Backquote eligibility follows Go 1.26.11 strconv/quote.go.
//! Copyright 2009 The Go Authors. All rights reserved. BSD-3-Clause.
//! Changes: a UTF-8 validation pass replaces its
//! rune-decoding loop, preserving its ASCII and BOM exclusions.
//! The complete upstream licenses must accompany binary distribution.

use std::{
    ffi::OsString,
    io::{self, Write},
};

use unicode_width::UnicodeWidthStr;

pub const SKILL: &str = "Install the cron-person skill using the Skills CLI:\n\n  npx skills add alexgorbatchev/cron-person-cli --skill cron-person\n\nSkill:\n\n  https://github.com/alexgorbatchev/cron-person-cli/tree/main/skills/cron-person\n";
const ALERT: &str = "ALERT: Agents must read `AGENT=1 cron-person skill` before using this tool.\n";

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub agent: bool,
    /// Zero leaves nonsized output unwrapped, as the original does.
    pub width: usize,
    pub east_asian: bool,
}

impl Options {
    pub fn detect(agent: bool) -> Self {
        let terminal = || {
            terminal_size::terminal_size_of(io::stdout())
                .map(|(terminal_size::Width(width), _)| usize::from(width))
        };
        Self {
            agent,
            width: terminal_width(std::env::var("COLUMNS").ok().as_deref(), terminal),
            east_asian: east_asian(),
        }
    }

    fn cells(self, text: &str) -> usize {
        if self.east_asian {
            text.width_cjk()
        } else {
            text.width()
        }
    }
}

/// COLUMNS takes priority, including a leading '+'. Whitespace, nonpositive and
/// overflowing values fall through to the process stdout's terminal width.
pub fn terminal_width(columns: Option<&str>, terminal: impl FnOnce() -> Option<usize>) -> usize {
    columns
        .and_then(|value| value.parse::<isize>().ok())
        .filter(|width| *width > 0)
        .map(|width| width as usize)
        .or_else(terminal)
        .unwrap_or(0)
}

fn east_asian() -> bool {
    match std::env::var_os("RUNEWIDTH_EASTASIAN") {
        Some(value) if !value.is_empty() => value.as_os_str() == std::ffi::OsStr::new("1"),
        _ => platform_east_asian(),
    }
}

#[cfg(windows)]
fn platform_east_asian() -> bool {
    if std::env::var_os("WT_SESSION").is_some_and(|value| !value.is_empty()) {
        return false;
    }
    matches!(
        // SAFETY: GetConsoleOutputCP takes no pointers or handles and has no caller
        // preconditions; zero indicates that no console code page is available.
        unsafe { windows_sys::Win32::System::Console::GetConsoleOutputCP() },
        932 | 51932 | 936 | 949 | 950
    )
}

#[cfg(not(windows))]
fn platform_east_asian() -> bool {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    locale_east_asian(&locale.to_string_lossy())
}

// The original go-runewidth locale policy, rather than a LANG prefix heuristic.
#[cfg(any(not(windows), test))]
pub fn locale_east_asian(locale: &str) -> bool {
    if matches!(locale, "C" | "POSIX") || locale.starts_with("C.") || locale.starts_with("C-") {
        return false;
    }
    let letters = locale.bytes().take_while(u8::is_ascii_lowercase).count();
    let mut rest = &locale[letters..];
    if (2..=3).contains(&letters) {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3 && bytes[0] == b'_' && bytes[1..3].iter().all(u8::is_ascii_uppercase) {
            rest = &rest[3..];
        }
    }
    let charset = if (2..=3).contains(&letters) && rest.starts_with('.') && rest.len() >= 2 {
        &rest[1..]
    } else {
        locale
    };
    let charset = charset.to_lowercase();
    if charset.ends_with("@cjk_narrow") {
        return false;
    }
    let charset = charset.split('@').next().unwrap_or_default();
    match charset {
        "utf-8" | "utf8" => ["ja", "ko", "zh"]
            .iter()
            .any(|prefix| locale.starts_with(prefix)),
        "jis" | "eucjp" | "euckr" | "euccn" | "sjis" | "cp932" | "cp51932" | "cp936" | "cp949"
        | "cp950" | "big5" | "gbk" | "gb2312" => true,
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Help(&'static str),
    UnknownTopic(Vec<OsString>),
    Skill,
}

/// The CLI flag parser and metadata renderer share the actual declared flags.
/// Hidden execution flags participate in parsing without appearing in help.
#[derive(Clone, Copy, Debug)]
pub struct ParsingFlag {
    pub name: &'static str,
    pub short: Option<u8>,
    pub kind: &'static str,
}

pub fn parsing_flags(path: &str, initialized: bool) -> Vec<ParsingFlag> {
    let Some(command) = command(path) else {
        return Vec::new();
    };
    let mut flags = local_flags(command, initialized);
    if !path.is_empty() {
        flags.extend(global_flags());
    }
    let mut flags: Vec<_> = flags
        .into_iter()
        .map(|flag| ParsingFlag {
            name: flag.name,
            short: flag.short.map(|short| short as u8),
            kind: flag.kind,
        })
        .collect();
    if path == "exec" {
        for name in ["trigger", "run-id-file"] {
            flags.push(ParsingFlag {
                name,
                short: None,
                kind: "string",
            });
        }
    }
    flags
}

pub struct ResolvedCommand {
    pub path: &'static str,
    pub args: Vec<OsString>,
    /// Cobra's root legacy-argument check runs before flag parsing.
    pub unknown_root: Option<OsString>,
    /// Index in the original arguments; root discovery has removed no tokens.
    pub unknown_root_index: Option<usize>,
}

/// Cobra Find strips each command's declared flags before descending, but help
/// and version are initialized only after discovery. An unknown option without
/// '=' therefore consumes the next discovery token, even if it is '--help'.
pub fn resolve_command(args: &[OsString]) -> ResolvedCommand {
    let mut path = "";
    let mut args = args.to_vec();
    loop {
        let Some(index) = first_command_arg(path, &args) else {
            return ResolvedCommand {
                path,
                args,
                unknown_root: None,
                unknown_root_index: None,
            };
        };
        let child = COMMANDS.iter().find(|child| {
            child.parent() == Some(path)
                && args[index].as_os_str() == std::ffi::OsStr::new(child.name())
        });
        let Some(child) = child else {
            return ResolvedCommand {
                path,
                unknown_root: path.is_empty().then(|| args[index].clone()),
                unknown_root_index: path.is_empty().then_some(index),
                args,
            };
        };
        path = child.path;
        args.remove(index);
    }
}

fn first_command_arg(path: &str, args: &[OsString]) -> Option<usize> {
    let flags = parsing_flags(path, false);
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let bytes = arg.as_encoded_bytes();
        if bytes == b"--" {
            break;
        }
        let consumes = if bytes.starts_with(b"--") && !bytes.contains(&b'=') {
            !flags
                .iter()
                .any(|flag| flag.name.as_bytes() == &bytes[2..] && flag.kind == "bool")
        } else if bytes.starts_with(b"-") && bytes.len() == 2 && !bytes.contains(&b'=') {
            !flags
                .iter()
                .any(|flag| flag.short == Some(bytes[1]) && flag.kind == "bool")
        } else {
            false
        };
        if consumes {
            index += 2;
        } else if !bytes.is_empty() && !bytes.starts_with(b"-") {
            return Some(index);
        } else {
            index += 1;
        }
    }
    None
}

/// Suggestions use Cobra's available-command predicate. Human help separately
/// suppresses completion and skill, so both must still be suggested here.
pub fn root_suggestion_names() -> impl Iterator<Item = &'static str> {
    COMMANDS
        .iter()
        .filter(|command| command.parent() == Some("") && command.path != "help")
        .map(CommandSpec::name)
}

/// Select help after the leading framework has resolved a command and parsed
/// flags. `path` excludes the binary name; `positionals` excludes parsed flags.
/// Unknown flags and invalid flag values must be rejected by the owning parser
/// before this call. Help wins over positional count validation, as in Cobra.
pub fn select(path: &str, help_requested: bool, positionals: &[OsString]) -> Option<Request> {
    let command = command(path)?;
    if help_requested {
        return Some(Request::Help(command.path));
    }
    if path == "help" {
        let target = resolve_command(positionals);
        return Some(if target.unknown_root.is_some() {
            Request::UnknownTopic(positionals.to_vec())
        } else {
            Request::Help(target.path)
        });
    }
    if path.is_empty() {
        // Find has already rejected unknown root commands. Root RunE ignores
        // remaining positionals, including words after an explicit '--'.
        return Some(Request::Help(""));
    }
    if positionals.is_empty() {
        if path == "skill" {
            return Some(Request::Skill);
        }
        if matches!(path, "" | "dir" | "crontab" | "task" | "completion") {
            return Some(Request::Help(command.path));
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
pub struct Output {
    pub stdout: Vec<u8>,
}

/// Render a selected help operation. An unknown help topic intentionally uses
/// stdout and succeeds, including root usage without initialized help/version
/// flags; that is the original CLI's actual output routing and flag lifecycle.
pub fn render(request: &Request, options: Options) -> Output {
    let text = match request {
        Request::Skill => SKILL.to_owned(),
        Request::Help(path) => command(path)
            .map(|command| screen(command, options, true, true))
            .unwrap_or_default(),
        Request::UnknownTopic(args) => {
            let names = args.iter().map(topic_quote).collect::<Vec<_>>().join(" ");
            format!(
                "Unknown help topic [{names}]\n{}",
                screen(command_root(), options, false, false)
            )
        }
    };
    Output {
        stdout: text.into_bytes(),
    }
}

/// Write metadata without hiding stream failures. The caller preserves the
/// original distinction: a help write error is printed bare and exits zero;
/// skill errors gain `writing the skill: ` and use ordinary error status.
pub fn write(request: &Request, options: Options, out: &mut impl Write) -> io::Result<()> {
    out.write_all(&render(request, options).stdout)
}

fn topic_quote(name: &OsString) -> String {
    let bytes = name.as_encoded_bytes();
    if let Ok(text) = std::str::from_utf8(bytes)
        && !text.contains(['`', '\u{feff}', '\u{7f}'])
        && text.chars().all(|c| c == '\t' || c >= ' ')
    {
        return format!("`{text}`");
    }
    cronrc_rs::port::native::quote(bytes)
}

struct CommandSpec {
    path: &'static str,
    usage: &'static str,
    short: &'static str,
    long: &'static str,
    summary: &'static str,
    description: &'static str,
    args: &'static [(&'static str, &'static str)],
    env: &'static [(&'static str, &'static str)],
    mutates: bool,
}

impl CommandSpec {
    fn name(&self) -> &'static str {
        self.usage.split(' ').next().unwrap_or_default()
    }
    fn full_path(&self) -> String {
        if self.path.is_empty() {
            "cron-person".into()
        } else {
            format!("cron-person {}", self.path)
        }
    }
    fn parent(&self) -> Option<&'static str> {
        if self.path.is_empty() {
            None
        } else {
            Some(self.path.rsplit_once(' ').map_or("", |(parent, _)| parent))
        }
    }
    fn visible(&self, human: bool) -> bool {
        self.path != "hook export"
            && self.path != "help"
            && (!human || (self.path != "skill" && self.path != "completion"))
    }
}

fn command(path: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|entry| entry.path == path)
}

fn command_root() -> &'static CommandSpec {
    // INFALLIBLE: the first static entry is the root command, checked in tests.
    &COMMANDS[0]
}

fn children(path: &str, human: bool) -> Vec<&'static CommandSpec> {
    COMMANDS
        .iter()
        .filter(|entry| entry.parent() == Some(path) && entry.visible(human))
        .collect()
}

/// Cobra's completion list includes generated help and completion commands.
pub fn completion_commands(path: &str) -> Vec<(&'static str, &'static str)> {
    let mut commands: Vec<_> = COMMANDS
        .iter()
        .filter(|entry| entry.parent() == Some(path) && entry.path != "hook export")
        .map(|entry| (entry.name(), entry.short))
        .collect();
    commands.sort_unstable_by_key(|entry| entry.0);
    commands
}

pub struct CompletionFlag {
    pub name: &'static str,
    pub short: Option<u8>,
    pub kind: &'static str,
    pub description: String,
    pub inherited: bool,
    pub hidden: bool,
}

/// Reuse the declared flags rather than maintaining a completion-only catalog.
pub fn completion_flags(path: &str) -> Vec<CompletionFlag> {
    let Some(command) = command(path) else {
        return Vec::new();
    };
    let mut flags: Vec<_> = local_flags(command, true)
        .into_iter()
        .map(|flag| CompletionFlag {
            name: flag.name,
            short: flag.short.map(|short| short as u8),
            kind: flag.kind,
            description: flag.description,
            inherited: false,
            hidden: false,
        })
        .collect();
    if !path.is_empty() {
        flags.extend(global_flags().into_iter().map(|flag| CompletionFlag {
            name: flag.name,
            short: flag.short.map(|short| short as u8),
            kind: flag.kind,
            description: flag.description,
            inherited: true,
            hidden: false,
        }));
    }
    if path == "exec" {
        for (name, description) in [
            ("trigger", "Trigger recorded with the run"),
            (
                "run-id-file",
                "File that receives the run ID once recording starts",
            ),
        ] {
            flags.push(CompletionFlag {
                name,
                short: None,
                kind: "string",
                description: description.into(),
                inherited: false,
                hidden: true,
            });
        }
    }
    flags.sort_unstable_by_key(|flag| flag.name);
    flags
}

struct Flag {
    name: &'static str,
    short: Option<char>,
    kind: &'static str,
    description: String,
    default: &'static str,
}

impl Flag {
    fn new(
        name: &'static str,
        short: Option<char>,
        kind: &'static str,
        description: impl Into<String>,
        default: &'static str,
    ) -> Self {
        Self {
            name,
            short,
            kind,
            description: description.into(),
            default,
        }
    }
    fn row(&self) -> Row {
        let prefix = self
            .short
            .map_or_else(|| "      --".into(), |short| format!("  -{short}, --"));
        let kind = if self.kind == "bool" {
            "".into()
        } else {
            format!(" {}", self.kind)
        };
        let default = if self.default.is_empty() {
            "".into()
        } else {
            format!(" (default {})", self.default)
        };
        Row {
            label: format!("{prefix}{}{kind}", self.name),
            description: format!("{}{default}", self.description),
            rail: "    ".into(),
        }
    }
}

fn global_flags() -> Vec<Flag> {
    vec![
        Flag::new(
            "config",
            None,
            "string",
            "Path to custom configuration file (default: $XDG_CONFIG_HOME/cron-person/config.json)",
            "",
        ),
        Flag::new(
            "store",
            None,
            "string",
            "Path to custom authorization state file (default: $XDG_STATE_HOME/cron-person/allowed.json)",
            "",
        ),
    ]
}

fn local_flags(command: &CommandSpec, initialized: bool) -> Vec<Flag> {
    let mut flags = Vec::new();
    if initialized {
        flags.push(Flag::new(
            "help",
            Some('h'),
            "bool",
            format!("help for {}", command.name()),
            "",
        ));
        if command.path.is_empty() {
            flags.push(Flag::new(
                "version",
                Some('v'),
                "bool",
                "version for cron-person",
                "",
            ));
        }
    }
    match command.path {
        "dashboard" => flags.push(Flag::new(
            "port",
            None,
            "int",
            "Local dashboard port (0 chooses an available port)",
            "8080",
        )),
        "task history" => {
            flags.push(Flag::new(
                "limit",
                None,
                "int",
                "Maximum number of runs to show (0 shows all)",
                "20",
            ));
            flags.push(Flag::new(
                "task",
                None,
                "string",
                "Show only runs of this task ID",
                "",
            ));
        }
        "task log" => {
            flags.push(Flag::new(
                "follow",
                Some('f'),
                "bool",
                "Keep printing output as it is captured until the run finishes",
                "",
            ));
            flags.push(Flag::new(
                "tail",
                None,
                "int",
                "Show only the last N output lines (0 shows all)",
                "",
            ));
        }
        path if path.starts_with("completion ") => flags.push(Flag::new(
            "no-descriptions",
            None,
            "bool",
            "disable completion descriptions",
            "",
        )),
        _ => {}
    }
    if command.path.is_empty() {
        flags.extend(global_flags());
    }
    flags.sort_by_key(|flag| flag.name);
    flags
}

fn usage(command: &CommandSpec, human: bool) -> String {
    let prefix = command
        .path
        .rsplit_once(' ')
        .map_or("cron-person", |(parent, _)| parent);
    let mut line = if command.path.is_empty() {
        "cron-person".into()
    } else if prefix == "cron-person" {
        format!("cron-person {}", command.usage)
    } else {
        format!("cron-person {prefix} {}", command.usage)
    };
    if command.path != "completion bash" {
        line.push_str(" [flags]");
    }
    if !children(command.path, human).is_empty() && !line.contains("[command]") {
        line.push_str(" [command]");
    }
    line
}

fn screen(command: &CommandSpec, options: Options, description: bool, initialized: bool) -> String {
    if options.agent {
        return agent_screen(command, initialized);
    }
    let mut screen = String::new();
    if description {
        let prose = if command.long.is_empty() {
            command.short
        } else {
            command.long
        };
        if !prose.is_empty() {
            screen.push_str(&format!("{}\n\n", wrap_prose(prose.trim(), options)));
        }
    }
    screen.push_str(&format!(
        "Usage:\n{}\n",
        wrap_prose(&format!("  {}", usage(command, true)), options)
    ));
    let args = named_rows(command.args);
    let env = named_rows(command.env);
    let mut tree = Vec::new();
    tree_rows(command.path, "", &mut tree);
    let column = args
        .iter()
        .chain(&tree)
        .chain(&env)
        .map(|row| options.cells(&row.label))
        .max()
        .unwrap_or(0)
        .max(20)
        + 2;
    for (heading, rows) in [
        ("Arguments:", &args),
        ("Available Commands:", &tree),
        ("Environment Variables:", &env),
    ] {
        if !rows.is_empty() {
            block(&mut screen, heading, rows, column, 2, options);
        }
    }
    let local: Vec<_> = local_flags(command, initialized)
        .iter()
        .map(Flag::row)
        .collect();
    if !local.is_empty() {
        flags_block(&mut screen, "Flags:", &local, options);
    }
    if !command.path.is_empty() {
        flags_block(
            &mut screen,
            "Global Flags:",
            &global_flags().iter().map(Flag::row).collect::<Vec<_>>(),
            options,
        );
    }
    if !tree.is_empty() {
        screen.push_str(&format!(
            "\n{}\n",
            wrap_prose(
                &format!(
                    "Use \"{} [command] --help\" for more information about a command.",
                    command.full_path()
                ),
                options
            )
        ));
    }
    screen
        .split('\n')
        .map(|line| line.trim_end_matches(' '))
        .collect::<Vec<_>>()
        .join("\n")
}

fn agent_screen(command: &CommandSpec, initialized: bool) -> String {
    let mut screen = format!("{ALERT}command: {}\n", command.full_path());
    let summary = if command.summary.is_empty() {
        command.short
    } else {
        command.summary
    };
    if !summary.is_empty() {
        screen.push_str(&format!("summary: {}\n", agent_value(summary, "  ")));
    }
    let desc = if command.description.is_empty() {
        command.long
    } else {
        command.description
    };
    if !desc.is_empty() {
        screen.push_str(&format!("description: {}\n", agent_value(desc, "  ")));
    }
    screen.push_str(&format!("usage: {}\n", usage(command, false)));
    for (heading, values) in [("args:", command.args), ("env:", command.env)] {
        if !values.is_empty() {
            screen.push_str(&format!("{heading}\n"));
            for (name, desc) in values {
                screen.push_str(&agent_item(name, desc, 0));
            }
        }
    }
    if command.mutates {
        screen.push_str("mutates_db: true\n");
    }
    let mut subs = String::new();
    agent_children(command.path, 0, &mut subs);
    if !subs.is_empty() {
        screen.push_str(&format!("subcommands:\n{subs}"));
    }
    let mut flags = local_flags(command, initialized);
    if !command.path.is_empty() {
        flags.extend(global_flags());
    }
    flags.sort_by_key(|flag| flag.name);
    if !flags.is_empty() {
        screen.push_str("flags:\n");
        for flag in flags {
            let short = flag
                .short
                .map_or_else(String::new, |short| format!("-{short}, "));
            let default = if flag.default.is_empty() {
                "".into()
            } else {
                format!(" (default: \"{}\")", flag.default)
            };
            screen.push_str(&format!(
                "  {short}--{} {}: {}{default}\n",
                flag.name,
                flag.kind,
                agent_value(&flag.description, "    ")
            ));
        }
    }
    screen
}

fn agent_children(path: &str, depth: usize, out: &mut String) {
    for child in children(path, false) {
        let summary = if child.summary.is_empty() {
            child.short
        } else {
            child.summary
        };
        out.push_str(&agent_item(child.usage, summary, depth));
        agent_children(child.path, depth + 1, out);
    }
}

fn agent_value(text: &str, continuation: &str) -> String {
    text.split('\n')
        .map(|line| line.replace('\t', " ").trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(&format!("\n{continuation}"))
}

fn agent_item(name: &str, desc: &str, depth: usize) -> String {
    let indent = "  ".repeat(depth + 1);
    let desc = agent_value(desc, &format!("{indent}  "));
    if desc.is_empty() {
        format!("{indent}- {}\n", name.trim())
    } else {
        format!("{indent}- {}: {desc}\n", name.trim())
    }
}

struct Row {
    label: String,
    description: String,
    rail: String,
}

fn named_rows(values: &[(&str, &str)]) -> Vec<Row> {
    values
        .iter()
        .map(|(name, desc)| Row {
            label: format!("  {name}"),
            description: (*desc).into(),
            rail: String::new(),
        })
        .collect()
}

fn tree_rows(path: &str, prefix: &str, rows: &mut Vec<Row>) {
    let children = children(path, true);
    for (index, child) in children.iter().enumerate() {
        let (branch, next) = if index + 1 == children.len() {
            ("╰─ ", "   ")
        } else {
            ("├─ ", "│  ")
        };
        let rail = format!("{prefix}{next}");
        rows.push(Row {
            label: format!("{prefix}{branch}{}", child.usage),
            description: child.short.into(),
            rail: rail.clone(),
        });
        tree_rows(child.path, &rail, rows);
    }
}

fn flags_block(out: &mut String, heading: &str, rows: &[Row], options: Options) {
    let column = rows
        .iter()
        .map(|row| options.cells(&row.label))
        .max()
        .unwrap_or(0)
        + 3;
    block(out, heading, rows, column, 3, options);
}

fn block(
    out: &mut String,
    heading: &str,
    rows: &[Row],
    column: usize,
    padding: usize,
    options: Options,
) {
    out.push_str(&format!("\n{}\n", wrap_prose(heading, options)));
    for row in rows {
        out.push_str(&row.render(column, padding, options));
    }
}

impl Row {
    fn render(&self, column: usize, padding: usize, options: Options) -> String {
        let body = self.label.trim_start_matches(' ');
        let indent = &self.label[..self.label.len() - body.len()];
        let labels = wrap_words(indent, body, &format!("{}  ", self.rail), options);
        if self.description.is_empty() {
            return join_lines(&labels);
        }
        let stacked =
            options.width > 0 && (options.width.saturating_sub(column) < 20 || labels.len() > 1);
        let (first, continuation) = if stacked {
            let prefix = format!("{}    ", self.rail);
            (prefix.clone(), prefix)
        } else {
            let label = &labels[labels.len() - 1];
            (
                format!(
                    "{label}{}",
                    " ".repeat(column.saturating_sub(options.cells(label)).max(padding))
                ),
                format!(
                    "{}{}",
                    self.rail,
                    " ".repeat(column.saturating_sub(options.cells(&self.rail)))
                ),
            )
        };
        let mut lines = Vec::new();
        for (index, line) in self.description.split('\n').enumerate() {
            let line = if options.width > 0 {
                expand_tabs(line, options)
            } else {
                line.into()
            };
            lines.extend(wrap_words(
                if index == 0 { &first } else { &continuation },
                &line,
                &continuation,
                options,
            ));
        }
        if stacked {
            join_lines(&labels) + &join_lines(&lines)
        } else {
            join_lines(&lines)
        }
    }
}

fn join_lines(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("{}\n", line.trim_end_matches(' ')))
        .collect()
}

/// Source-derived word wrapping: preserve repeated spaces, never split a word,
/// keep its label/rail on continuation lines, and expand tabs only when sized.
pub fn wrap_prose(text: &str, options: Options) -> String {
    if options.width == 0 {
        return text.into();
    }
    text.split('\n')
        .map(|line| {
            let expanded = expand_tabs(line, options);
            let line = expanded.trim_end_matches(' ');
            let body = line.trim_start_matches(' ');
            let indent = &line[..line.len() - body.len()];
            wrap_words(indent, body, indent, options).join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn expand_tabs(text: &str, options: Options) -> String {
    let mut expanded = String::new();
    for ch in text.chars() {
        if ch == '\t' {
            expanded.push_str(&" ".repeat(8 - options.cells(&expanded) % 8));
        } else {
            expanded.push(ch);
        }
    }
    expanded
}

fn wrap_words(first: &str, mut text: &str, continuation: &str, options: Options) -> Vec<String> {
    if options.width == 0 {
        return vec![format!("{first}{text}")];
    }
    let mut lines = Vec::new();
    let mut line = first.to_owned();
    let mut empty = first == continuation || first.trim().is_empty();
    while !text.is_empty() {
        let rest = text.trim_start_matches(' ');
        let gap = &text[..text.len() - rest.len()];
        let end = rest.find(' ').unwrap_or(rest.len());
        let word = &rest[..end];
        if !empty && options.cells(&line) + options.cells(gap) + options.cells(word) > options.width
        {
            lines.push(line);
            line = continuation.into();
            empty = true;
        }
        if !empty {
            line.push_str(gap);
        }
        line.push_str(word);
        empty = false;
        text = &rest[end..];
    }
    lines.push(line);
    lines
}

// Command content is translated from the current Go command definitions and catalog.
const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        path: "",
        usage: "cron-person",
        short: "Higher-order per-directory crontab manager with direnv-style shell integration",
        long: "cron-person is a higher-order crontab manager that executes cron tasks in their respective directory contexts with direnv-style allow/deny authorization.",
        summary: "Higher-order per-directory crontab manager with direnv-style shell integration",
        description: "Higher-order per-directory crontab manager that executes tasks in their respective directory contexts with direnv-style allow/deny authorization.",
        args: &[],
        env: &[
            (
                "AGENT",
                "Set to 1, true, or yes for compact agent-mode output",
            ),
            (
                "XDG_STATE_HOME",
                "Base directory for the default store and run history",
            ),
            (
                "XDG_CONFIG_HOME",
                "Base directory for the default configuration file",
            ),
            (
                "SHELL",
                "Shell that runs tasks when .cronrc does not set SHELL",
            ),
        ],
        mutates: false,
    },
    CommandSpec {
        path: "allow",
        usage: "allow [path]",
        short: "Authorize .cronrc in the specified directory",
        long: "",
        summary: "Authorize .cronrc in directory",
        description: "Computes SHA-256 hash and records directory as authorized to execute.",
        args: &[(
            "[path]",
            "Target directory containing .cronrc (defaults to current directory or nearest ancestor)",
        )],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "completion",
        usage: "completion",
        short: "Generate the autocompletion script for the specified shell",
        long: "Generate the autocompletion script for cron-person for the specified shell.\nSee each sub-command's help for details on how to use the generated script.\n",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "completion bash",
        usage: "bash",
        short: "Generate the autocompletion script for bash",
        long: "Generate the autocompletion script for the bash shell.\n\nThis script depends on the 'bash-completion' package.\nIf it is not installed already, you can install it via your OS's package manager.\n\nTo load completions in your current shell session:\n\n\tsource <(cron-person completion bash)\n\nTo load completions for every new session, execute once:\n\n#### Linux:\n\n\tcron-person completion bash > /etc/bash_completion.d/cron-person\n\n#### macOS:\n\n\tcron-person completion bash > $(brew --prefix)/etc/bash_completion.d/cron-person\n\nYou will need to start a new shell for this setup to take effect.\n",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "completion fish",
        usage: "fish",
        short: "Generate the autocompletion script for fish",
        long: "Generate the autocompletion script for the fish shell.\n\nTo load completions in your current shell session:\n\n\tcron-person completion fish | source\n\nTo load completions for every new session, execute once:\n\n\tcron-person completion fish > ~/.config/fish/completions/cron-person.fish\n\nYou will need to start a new shell for this setup to take effect.\n",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "completion powershell",
        usage: "powershell",
        short: "Generate the autocompletion script for powershell",
        long: "Generate the autocompletion script for powershell.\n\nTo load completions in your current shell session:\n\n\tcron-person completion powershell | Out-String | Invoke-Expression\n\nTo load completions for every new session, add the output of the above command\nto your powershell profile.\n",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "completion zsh",
        usage: "zsh",
        short: "Generate the autocompletion script for zsh",
        long: "Generate the autocompletion script for the zsh shell.\n\nIf shell completion is not already enabled in your environment you will need\nto enable it.  You can execute the following once:\n\n\techo \"autoload -U compinit; compinit\" >> ~/.zshrc\n\nTo load completions in your current shell session:\n\n\tsource <(cron-person completion zsh)\n\nTo load completions for every new session, execute once:\n\n#### Linux:\n\n\tcron-person completion zsh > \"${fpath[1]}/_cron-person\"\n\n#### macOS:\n\n\tcron-person completion zsh > $(brew --prefix)/share/zsh/site-functions/_cron-person\n\nYou will need to start a new shell for this setup to take effect.\n",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "crontab",
        usage: "crontab",
        short: "Synchronize and inspect system crontab integration",
        long: "",
        summary: "Synchronize and inspect system crontab integration",
        description: "Commands to generate, inspect, install, and remove managed user crontab blocks.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "crontab show",
        usage: "show",
        short: "Preview generated crontab block without modifying crontab",
        long: "",
        summary: "Preview generated crontab block without modifying crontab",
        description: "Prints the formatted crontab block that would be written to the system crontab.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "crontab sync",
        usage: "sync",
        short: "Compile authorized directory jobs and install into user crontab",
        long: "",
        summary: "Compile authorized directory jobs and install into user crontab",
        description: "Compiles all authorized tasks into a managed block and updates system crontab via crontab(1).",
        args: &[],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "crontab uninstall",
        usage: "uninstall",
        short: "Remove cron-person managed block from system crontab",
        long: "",
        summary: "Remove cron-person managed block from system crontab",
        description: "Strips the managed block from the active user crontab while keeping other user jobs intact.",
        args: &[],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "dashboard",
        usage: "dashboard",
        short: "Serve the bundled local CRUD dashboard",
        long: "",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "deny",
        usage: "deny [path]",
        short: "Revoke authorization for the specified directory",
        long: "",
        summary: "Revoke authorization for directory",
        description: "Removes directory from authorization store to prevent task execution.",
        args: &[(
            "[path]",
            "Target directory containing .cronrc (defaults to current directory or nearest ancestor)",
        )],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "dir",
        usage: "dir",
        short: "Inspect and manage directory authorizations and .cronrc configurations",
        long: "",
        summary: "Inspect and manage directory authorizations and .cronrc configurations",
        description: "Commands for managing authorized directories and inspecting their .cronrc configurations.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "dir allow",
        usage: "allow [path]",
        short: "Authorize .cronrc in the specified directory",
        long: "",
        summary: "Authorize .cronrc in the specified directory",
        description: "Records SHA-256 digest of .cronrc to authorize it for automated execution.",
        args: &[(
            "[path]",
            "Directory containing .cronrc (defaults to current directory or nearest ancestor)",
        )],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "dir check",
        usage: "check [path]",
        short: "Validate syntax and parseability of a .cronrc file",
        long: "",
        summary: "Validate syntax and parseability of a .cronrc file",
        description: "Parses .cronrc in the given directory and prints detected schedule lines and environment variables.",
        args: &[(
            "[path]",
            "Directory containing .cronrc to check (defaults to current directory)",
        )],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "dir deny",
        usage: "deny [path]",
        short: "Revoke authorization for the specified directory",
        long: "",
        summary: "Revoke authorization for the specified directory",
        description: "Revokes authorization for the specified directory, blocking cron runs.",
        args: &[(
            "[path]",
            "Directory containing .cronrc (defaults to current directory or nearest ancestor)",
        )],
        env: &[],
        mutates: true,
    },
    CommandSpec {
        path: "dir status",
        usage: "status [path]",
        short: "Show status and tasks for a specific directory",
        long: "",
        summary: "Show status and tasks for a specific directory",
        description: "Inspects authorization status, recorded hash, and task list for a directory.",
        args: &[(
            "[path]",
            "Directory to inspect (defaults to current directory)",
        )],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "exec",
        usage: "exec <dir> [--] <command...>",
        short: "Execute a command in an authorized directory with cwd and .cronrc environment",
        long: "",
        summary: "Execute a command in an authorized directory with cwd and environment",
        description: "Underlying execution engine invoked by crontab runner: verifies authorization, sets cwd, and runs command.",
        args: &[
            ("<dir>", "Target directory path"),
            ("<command...>", "Shell command to execute in directory"),
        ],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "help",
        usage: "help [command]",
        short: "Help about any command",
        long: "Help provides help for any command in the application.\nSimply type cron-person help [path to command] for full details.",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "hook",
        usage: "hook <bash|zsh|fish>",
        short: "Generate shell integration hook script",
        long: "",
        summary: "Generate shell integration hook script",
        description: "Prints hook script for bash, zsh, or fish for direnv-like prompt warnings on unauthorized .cronrc files.",
        args: &[("<bash|zsh|fish>", "Target shell name")],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "hook export",
        usage: "export [shell]",
        short: "Evaluate and inspect directory state on shell prompt hook",
        long: "",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "skill",
        usage: "skill",
        short: "Print how to install the agent skill",
        long: "",
        summary: "",
        description: "",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "status",
        usage: "status",
        short: "Display overall system status and every tracked directory",
        long: "",
        summary: "Display overall system status and every tracked directory",
        description: "Summarizes tracked and allowed directories, scheduled tasks, and the configuration, then lists each tracked directory with its authorization status, task count, and why any directory's tasks cannot run.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "task",
        usage: "task",
        short: "Inspect and trigger scheduled tasks",
        long: "",
        summary: "Inspect and trigger scheduled tasks",
        description: "Commands for listing, manually triggering, and reviewing the run history of individual tasks.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "task history",
        usage: "history [dir]",
        short: "List recent task runs, newest first",
        long: "",
        summary: "List recent task runs, newest first",
        description: "Lists recorded runs from cron and manual triggers, including refused runs, from <store dir>/runs. Filter by directory or task ID; --limit 0 lists all.",
        args: &[(
            "[dir]",
            "Show only runs of tasks in this directory (defaults to all directories)",
        )],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "task list",
        usage: "list",
        short: "List all tasks defined across all authorized directories",
        long: "",
        summary: "List all tasks defined across all authorized directories",
        description: "Displays all active tasks grouped by directory with their cron schedules.",
        args: &[],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "task log",
        usage: "log <run-id>",
        short: "Show the details and captured output of a task run",
        long: "",
        summary: "Show the details and captured output of a task run",
        description: "Prints run metadata followed by the captured output, with each line prefixed [out] or [err] by stream.",
        args: &[("<run-id>", "Run ID shown by task history")],
        env: &[],
        mutates: false,
    },
    CommandSpec {
        path: "task run",
        usage: "run <dir> <command...>",
        short: "Manually execute a task inside a target directory with its .cronrc environment",
        long: "",
        summary: "Manually execute a task inside a target directory",
        description: "Executes the specified command inside the target directory with .cronrc environment variables loaded.",
        args: &[
            ("<dir>", "Directory path containing .cronrc"),
            ("<command...>", "Shell command string to execute"),
        ],
        env: &[],
        mutates: false,
    },
];

#[cfg(test)]
mod locale_tests {
    #[test]
    fn charset_policy_matches_go_runewidth() {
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
            assert!(!super::locale_east_asian(locale), "{locale}");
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
            assert!(super::locale_east_asian(locale), "{locale}");
        }
    }
}
