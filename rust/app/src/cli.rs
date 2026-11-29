use std::ffi::OsString;

use clap::{Arg, ArgAction, Command, value_parser};

// Help discovery, flag diagnostics and argument validation below are adapted
// from Cobra v1.10.2 command.go, args.go and cobra.go (Copyright 2013-2023 The
// Cobra Authors, Apache-2.0), pflag v1.0.9 flag.go/errors.go (Copyright 2009/2012
// The Go Authors and Copyright 2012 Alex Ogier, BSD-3-Clause), and Go 1.26.11
// internal/strconv/atoi.go (Copyright 2009 The Go Authors, BSD-3-Clause).
// Changes: a read-only metadata front door replaces framework mutation. Valid
// operational commands continue through the existing native unit parser.

/// Resolve and validate the metadata operation before unit dispatch. This does
/// not execute operations or replace the native unit's typed parser matches.
/// Root's legacy unknown-command check precedes flag parsing; help then wins
/// over positional validation, and root version handling precedes RunE.
pub fn help_request(argv: &[OsString]) -> Result<Option<crate::help::Request>, Vec<u8>> {
    use crate::help;

    let resolved = help::resolve_command(argv);
    if let Some(unknown) = resolved.unknown_root {
        // Cobra's dynamic completion protocol is outside the metadata catalog.
        if matches!(unknown.to_str(), Some("__complete" | "__completeNoDesc")) {
            return Ok(None);
        }
        return Err(unknown_command("", &unknown, true));
    }
    let parsed = parse_help_flags(resolved.path, &resolved.args)?;
    if parsed.help {
        return Ok(help::select(resolved.path, true, &parsed.positionals));
    }
    if parsed.version {
        return Ok(None);
    }
    if let Some(request) = help::select(resolved.path, false, &parsed.positionals) {
        return Ok(Some(request));
    }
    validate_positionals(resolved.path, &parsed.positionals)?;
    Ok(None)
}

#[derive(Default)]
struct HelpFlags {
    help: bool,
    version: bool,
    positionals: Vec<OsString>,
}

fn parse_help_flags(path: &str, args: &[OsString]) -> Result<HelpFlags, Vec<u8>> {
    let flags = crate::help::parsing_flags(path, true);
    let mut parsed = HelpFlags::default();
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        index += 1;
        let bytes = arg.as_encoded_bytes();
        if bytes == b"--" {
            parsed.positionals.extend_from_slice(&args[index..]);
            break;
        }
        if bytes.len() < 2 || bytes[0] != b'-' {
            parsed.positionals.push(arg.clone());
            continue;
        }
        if bytes.starts_with(b"--") {
            let name = &bytes[2..];
            if matches!(name.first(), Some(b'-' | b'=')) {
                return Err([b"bad flag syntax: ".as_slice(), bytes].concat());
            }
            let split = name.iter().position(|byte| *byte == b'=');
            let (name, explicit) =
                split.map_or((name, None), |at| (&name[..at], Some(&name[at + 1..])));
            let Some(flag) = flags.iter().find(|flag| flag.name.as_bytes() == name) else {
                return Err([b"unknown flag: --".as_slice(), name].concat());
            };
            let value = if let Some(value) = explicit {
                value
            } else if flag.kind == "bool" {
                b"true".as_slice()
            } else if let Some(value) = args.get(index) {
                index += 1;
                value.as_encoded_bytes()
            } else {
                return Err([b"flag needs an argument: --".as_slice(), name].concat());
            };
            set_help_flag(&mut parsed, *flag, value)?;
        } else {
            let mut shorts = &bytes[1..];
            while let Some(short) = shorts.first().copied() {
                let Some(flag) = flags.iter().find(|flag| flag.short == Some(short)) else {
                    return Err([
                        b"unknown shorthand flag: ".as_slice(),
                        quote_shorthand(short).as_bytes(),
                        b" in -",
                        shorts,
                    ]
                    .concat());
                };
                let value = if shorts.len() > 2 && shorts[1] == b'=' {
                    let value = &shorts[2..];
                    shorts = &[];
                    value
                } else {
                    // Every shorthand declared by this application is boolean.
                    shorts = &shorts[1..];
                    b"true".as_slice()
                };
                set_help_flag(&mut parsed, *flag, value)?;
            }
        }
    }
    Ok(parsed)
}

fn set_help_flag(
    parsed: &mut HelpFlags,
    flag: crate::help::ParsingFlag,
    value: &[u8],
) -> Result<(), Vec<u8>> {
    let (function, problem) = match flag.kind {
        "bool" => {
            let boolean = match value {
                b"1" | b"t" | b"T" | b"TRUE" | b"true" | b"True" => Some(true),
                b"0" | b"f" | b"F" | b"FALSE" | b"false" | b"False" => Some(false),
                _ => None,
            };
            if let Some(value) = boolean {
                if flag.name == "help" {
                    parsed.help = value;
                } else if flag.name == "version" {
                    parsed.version = value;
                }
                return Ok(());
            }
            ("ParseBool", "invalid syntax")
        }
        "int" => match integer_problem(value) {
            None => return Ok(()),
            Some(problem) => ("ParseInt", problem),
        },
        _ => return Ok(()),
    };
    let name = flag.short.map_or_else(
        || format!("--{}", flag.name),
        |short| format!("-{}, --{}", char::from(short), flag.name),
    );
    let quoted = cronrc_rs::native::quote(value);
    Err(format!(
        "invalid argument {quoted} for {} flag: strconv.{function}: parsing {quoted}: {problem}",
        cronrc_rs::native::quote(name.as_bytes())
    )
    .into_bytes())
}

/// Validate pflag's signed 64-bit, base-zero integer syntax. Its unsigned scan
/// reports overflow before later invalid digits/underscores; signed overflow is
/// checked only after the scan, so error precedence is observable in help.
fn integer_problem(value: &[u8]) -> Option<&'static str> {
    const SYNTAX: &str = "invalid syntax";
    const RANGE: &str = "value out of range";
    let negative = value.first() == Some(&b'-');
    let unsigned = if matches!(value.first(), Some(b'+' | b'-')) {
        &value[1..]
    } else {
        value
    };
    if unsigned.is_empty() {
        return Some(SYNTAX);
    }
    let (base, digits, prefix) = if unsigned[0] == b'0' {
        match unsigned
            .get(1)
            .copied()
            .map(|byte| byte.to_ascii_lowercase())
        {
            Some(b'b') if unsigned.len() >= 3 => (2, &unsigned[2..], true),
            Some(b'o') if unsigned.len() >= 3 => (8, &unsigned[2..], true),
            Some(b'x') if unsigned.len() >= 3 => (16, &unsigned[2..], true),
            _ => (8, &unsigned[1..], false),
        }
    } else {
        (10, unsigned, false)
    };
    let mut number = 0_u64;
    let mut separator = false;
    let mut previous_digit = prefix || unsigned[0] == b'0';
    let mut bad_separator = false;
    for &byte in digits {
        if byte == b'_' {
            bad_separator |= !previous_digit;
            separator = true;
            previous_digit = false;
            continue;
        }
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'z' => byte - b'a' + 10,
            b'A'..=b'Z' => byte - b'A' + 10,
            _ => return Some(SYNTAX),
        };
        if u64::from(digit) >= base {
            return Some(SYNTAX);
        }
        number = match number
            .checked_mul(base)
            .and_then(|number| number.checked_add(u64::from(digit)))
        {
            Some(number) => number,
            None => return Some(RANGE),
        };
        previous_digit = true;
    }
    if separator && (bad_separator || !previous_digit) {
        return Some(SYNTAX);
    }
    if number > i64::MAX as u64 + u64::from(negative) {
        return Some(RANGE);
    }
    None
}

fn validate_positionals(path: &str, args: &[OsString]) -> Result<(), Vec<u8>> {
    let (minimum, maximum) = match path {
        "allow" | "deny" | "dir allow" | "dir deny" | "dir check" | "dir status"
        | "task history" | "hook export" => (0, 1),
        "hook" | "task log" => (1, 1),
        "exec" | "task run" => (2, usize::MAX),
        _ => (0, 0),
    };
    if maximum == 0 && !args.is_empty() {
        return Err(unknown_command(path, &args[0], false));
    }
    let error = if args.len() < minimum {
        if minimum == maximum {
            format!("accepts {minimum} arg(s), received {}", args.len())
        } else {
            format!(
                "requires at least {minimum} arg(s), only received {}",
                args.len()
            )
        }
    } else if args.len() > maximum {
        if minimum == maximum {
            format!("accepts {maximum} arg(s), received {}", args.len())
        } else {
            format!("accepts at most {maximum} arg(s), received {}", args.len())
        }
    } else {
        return Ok(());
    };
    Err(error.into_bytes())
}

fn quote_shorthand(short: u8) -> String {
    match short {
        b'\'' => "'\\''".into(),
        b'"' => "'\"'".into(),
        _ => {
            let rune = char::from(short).to_string();
            let quoted = cronrc_rs::native::quote(rune.as_bytes());
            format!("'{}'", &quoted[1..quoted.len() - 1])
        }
    }
}

fn unknown_command(path: &str, name: &std::ffi::OsStr, suggest: bool) -> Vec<u8> {
    let full_path = if path.is_empty() {
        ROOT.into()
    } else {
        format!("{ROOT} {path}")
    };
    let mut message = format!(
        "unknown command {} for {}",
        cronrc_rs::native::quote(name.as_encoded_bytes()),
        cronrc_rs::native::quote(full_path.as_bytes())
    );
    if suggest {
        // Cobra's distance operates on lowercase UTF-8 bytes, not characters.
        let lower: String = name
            .to_string_lossy()
            .chars()
            .map(|rune| rune.to_lowercase().next().unwrap_or(rune))
            .collect();
        let suggestions: Vec<_> = crate::help::root_suggestion_names()
            .filter(|candidate| {
                candidate.starts_with(&lower)
                    || levenshtein(lower.as_bytes(), candidate.as_bytes()) <= 2
            })
            .collect();
        if !suggestions.is_empty() {
            message.push_str("\n\nDid you mean this?\n");
            for suggestion in suggestions {
                message.push_str(&format!("\t{suggestion}\n"));
            }
        }
    }
    message.into_bytes()
}

fn levenshtein(left: &[u8], right: &[u8]) -> usize {
    let mut row: Vec<_> = (0..=right.len()).collect();
    for (index, &left) in left.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (index, &right) in right.iter().enumerate() {
            let above = row[index + 1];
            row[index + 1] = if left == right {
                diagonal
            } else {
                1 + above.min(row[index]).min(diagonal)
            };
            diagonal = above;
        }
    }
    row[right.len()]
}

/// The command `units::dispatch` gets when argv names no subcommand.
pub const ROOT: &str = "cron-person";

pub fn get_store(matches: &clap::ArgMatches) -> store_rs::store::Result<store_rs::store::Store> {
    store_rs::store::Store::new(store_path(matches)?)
}

pub fn store_path(matches: &clap::ArgMatches) -> store_rs::store::Result<std::path::PathBuf> {
    use std::path::Path;
    use store_rs::store;

    let path = match matches.get_one::<OsString>("store") {
        Some(path) if !path.is_empty() => Path::new(path).to_owned(),
        _ => store::default_store_path().map_err(|error| {
            store::Error::Context("resolving store path".into(), Box::new(error))
        })?,
    };
    store::absolute(&path)
}

pub fn config_path(matches: &clap::ArgMatches) -> store_rs::store::Result<std::path::PathBuf> {
    use std::path::PathBuf;
    use store_rs::store;
    let path = match matches.get_one::<OsString>("config") {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => config_rs::port::default_path_os(
            &std::env::var_os("XDG_CONFIG_HOME").unwrap_or_default(),
            crate::output::home().as_deref(),
        )
        .map_err(|error| store::Error::Message(format!("resolving config path: {error}")))?,
    };
    store::absolute(&path)
}

fn rest() -> Arg {
    Arg::new("args")
        .num_args(0..)
        .trailing_var_arg(true)
        .allow_hyphen_values(true)
        .value_parser(value_parser!(OsString))
}

// pflag accepts base-prefixed and legacy octal integers. Keep those parser
// forms on the original until the final parser lift rather than treating
// an octal value as decimal.
fn history_count(value: &str) -> Result<i64, String> {
    let digits = value.trim_start_matches(['+', '-']);
    if digits.len() > 1 && digits.starts_with('0') {
        return Err("nondecimal history count requires the original parser".into());
    }
    value.parse::<i64>().map_err(|error| error.to_string())
}

/// Routes argv to a command. Anything this parser rejects runs the original, so it never
/// has to match every way the original accepts its arguments.
pub fn command() -> Command {
    Command::new(ROOT)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .arg(
            Arg::new("store")
                .long("store")
                .global(true)
                .overrides_with("store")
                .allow_hyphen_values(true)
                .value_parser(value_parser!(OsString)),
        )
        .arg(
            Arg::new("config")
                .long("config")
                .global(true)
                .overrides_with("config")
                .allow_hyphen_values(true)
                .value_parser(value_parser!(OsString)),
        )
        .arg(rest())
        .subcommand(
            Command::new("allow")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("completion")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("crontab")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("dashboard")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("deny")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("dir")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("exec")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(
                    Arg::new("trigger")
                        .long("trigger")
                        .hide(true)
                        .default_value("cron")
                        .overrides_with("trigger")
                        .allow_hyphen_values(true)
                        .value_parser(value_parser!(OsString)),
                )
                .arg(
                    Arg::new("run-id-file")
                        .long("run-id-file")
                        .hide(true)
                        .default_value("")
                        .overrides_with("run-id-file")
                        .allow_hyphen_values(true)
                        .value_parser(value_parser!(OsString)),
                )
                .arg(rest().trailing_var_arg(false).allow_hyphen_values(false)),
        )
        .subcommand(
            Command::new("help")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("hook")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest().trailing_var_arg(false).allow_hyphen_values(false)),
        )
        .subcommand(
            Command::new("skill")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("status")
                .disable_help_flag(true)
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(rest()),
        )
        .subcommand(
            Command::new("task")
                .disable_help_flag(true)
                .subcommand(
                    Command::new("run")
                        .disable_help_flag(true)
                        .arg(Arg::new("help").long("help").action(ArgAction::Count))
                        .arg(rest().trailing_var_arg(false).allow_hyphen_values(false)),
                )
                .subcommand(
                    Command::new("history")
                        .disable_help_flag(true)
                        .arg(Arg::new("help").long("help").action(ArgAction::Count))
                        .arg(
                            Arg::new("task")
                                .long("task")
                                .overrides_with("task")
                                .value_parser(value_parser!(OsString)),
                        )
                        .arg(
                            Arg::new("limit")
                                .long("limit")
                                .default_value("20")
                                .overrides_with("limit")
                                .allow_negative_numbers(true)
                                .value_parser(history_count),
                        )
                        .arg(
                            Arg::new("dir")
                                .num_args(0..=1)
                                .value_parser(value_parser!(OsString)),
                        ),
                )
                .subcommand(
                    Command::new("log")
                        .disable_help_flag(true)
                        .arg(Arg::new("help").long("help").action(ArgAction::Count))
                        .arg(
                            Arg::new("tail")
                                .long("tail")
                                .default_value("0")
                                .overrides_with("tail")
                                .allow_negative_numbers(true)
                                .value_parser(history_count),
                        )
                        .arg(
                            Arg::new("follow")
                                .long("follow")
                                .short('f')
                                .action(ArgAction::Set)
                                .num_args(0..=1)
                                .require_equals(true)
                                .default_missing_value("true")
                                .default_value("false")
                                .overrides_with("follow")
                                .value_parser(value_parser!(bool)),
                        )
                        .arg(
                            Arg::new("id")
                                .required(true)
                                .value_parser(value_parser!(OsString)),
                        ),
                )
                .arg(Arg::new("help").long("help").action(ArgAction::Count))
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .num_args(1)
                        .action(ArgAction::Append)
                        .value_parser(value_parser!(OsString)),
                )
                .arg(
                    Arg::new("tail")
                        .long("tail")
                        .num_args(1)
                        .action(ArgAction::Append)
                        .value_parser(value_parser!(OsString)),
                )
                .arg(rest()),
        )
}
