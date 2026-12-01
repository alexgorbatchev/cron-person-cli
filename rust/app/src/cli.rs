use std::ffi::{OsStr, OsString};

use clap::{Arg, ArgAction, Command, value_parser};

// Help discovery, flag diagnostics and argument validation below are adapted
// from Cobra v1.10.2 command.go, args.go and cobra.go (Copyright 2013-2023 The
// Cobra Authors, Apache-2.0), pflag v1.0.9 flag.go/errors.go (Copyright 2009/2012
// The Go Authors and Copyright 2012 Alex Ogier, BSD-3-Clause), and Go 1.26.11
// internal/strconv/atoi.go (Copyright 2009 The Go Authors, BSD-3-Clause).
// Changes: metadata resolution replaces framework mutation; validated original
// flag spellings are normalized into the native units' typed clap matches.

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
    let parsed = parse_flags(resolved.path, &resolved.args)?;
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
struct ParsedFlags {
    help: bool,
    version: bool,
    positionals: Vec<OsString>,
    values: Vec<(crate::help::ParsingFlag, OsString)>,
}

pub(crate) struct CompletionValidation {
    pub help: bool,
    pub version: bool,
    pub positionals: Vec<OsString>,
    pub changed: Vec<&'static str>,
    pub no_descriptions: bool,
}

/// Completion observes changed flags independently from their effective value;
/// explicit help=false still suppresses candidates in Cobra's protocol.
pub(crate) fn completion_validation(
    path: &str,
    args: &[OsString],
) -> Result<CompletionValidation, Vec<u8>> {
    let parsed = parse_flags(path, args)?;
    Ok(CompletionValidation {
        help: parsed.help,
        version: parsed.version,
        changed: parsed.values.iter().map(|(flag, _)| flag.name).collect(),
        no_descriptions: parsed
            .values
            .iter()
            .any(|(flag, value)| flag.name == "no-descriptions" && value == "true"),
        positionals: parsed.positionals,
    })
}

fn parse_flags(path: &str, args: &[OsString]) -> Result<ParsedFlags, Vec<u8>> {
    let flags = crate::help::parsing_flags(path, true);
    let mut parsed = ParsedFlags::default();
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
            set_flag(&mut parsed, *flag, value)?;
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
                set_flag(&mut parsed, *flag, value)?;
            }
        }
    }
    Ok(parsed)
}

fn set_flag(
    parsed: &mut ParsedFlags,
    flag: crate::help::ParsingFlag,
    value: &[u8],
) -> Result<(), Vec<u8>> {
    let validated = match flag.kind {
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
                Ok(OsString::from(if value { "true" } else { "false" }))
            } else {
                Err(("ParseBool", "invalid syntax"))
            }
        }
        "int" => match integer_value(value) {
            Ok(value) => Ok(OsString::from(value.to_string())),
            Err(problem) => Err(("ParseInt", problem)),
        },
        _ => {
            // SAFETY: the bytes come from this process's OsStr encoding and are
            // whole values or split immediately after the ASCII '=' delimiter.
            Ok(unsafe { OsStr::from_encoded_bytes_unchecked(value) }.to_owned())
        }
    };
    let (function, problem) = match validated {
        Ok(value) => {
            if let Some(previous) = parsed
                .values
                .iter_mut()
                .find(|(old, _)| old.name == flag.name)
            {
                previous.1 = value;
            } else {
                parsed.values.push((flag, value));
            }
            return Ok(());
        }
        Err(error) => error,
    };
    let name = flag.short.map_or_else(
        || format!("--{}", flag.name),
        |short| format!("-{}, --{}", char::from(short), flag.name),
    );
    let quoted = cronrc_rs::port::native::quote(value);
    Err(format!(
        "invalid argument {quoted} for {} flag: strconv.{function}: parsing {quoted}: {problem}",
        cronrc_rs::port::native::quote(name.as_bytes())
    )
    .into_bytes())
}

/// Validate pflag's signed 64-bit, base-zero integer syntax. Its unsigned scan
/// reports overflow before later invalid digits/underscores; signed overflow is
/// checked only after the scan, so error precedence is observable in help.
fn integer_value(value: &[u8]) -> Result<i64, &'static str> {
    const SYNTAX: &str = "invalid syntax";
    const RANGE: &str = "value out of range";
    let negative = value.first() == Some(&b'-');
    let unsigned = if matches!(value.first(), Some(b'+' | b'-')) {
        &value[1..]
    } else {
        value
    };
    if unsigned.is_empty() {
        return Err(SYNTAX);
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
            _ => return Err(SYNTAX),
        };
        if u64::from(digit) >= base {
            return Err(SYNTAX);
        }
        number = match number
            .checked_mul(base)
            .and_then(|number| number.checked_add(u64::from(digit)))
        {
            Some(number) => number,
            None => return Err(RANGE),
        };
        previous_digit = true;
    }
    if separator && (bad_separator || !previous_digit) {
        return Err(SYNTAX);
    }
    if number > i64::MAX as u64 + u64::from(negative) {
        return Err(RANGE);
    }
    Ok(if negative {
        (number as i64).wrapping_neg()
    } else {
        number as i64
    })
}

/// Convert an operational invocation to existing typed unit matches. Discovery,
/// diagnostics, flag value validation and positional validation share the help
/// front door. Only metadata/version requests and Cobra's dynamic completion
/// protocol are outside this route; valid operations never use parser fallback.
pub fn operational_matches(argv: &[OsString]) -> Result<Option<clap::ArgMatches>, Vec<u8>> {
    let resolved = crate::help::resolve_command(argv);
    if let Some(unknown) = resolved.unknown_root {
        if matches!(unknown.to_str(), Some("__complete" | "__completeNoDesc")) {
            return Ok(None);
        }
        return Err(unknown_command("", &unknown, true));
    }
    let parsed = parse_flags(resolved.path, &resolved.args)?;
    if parsed.help
        || parsed.version
        || crate::help::select(resolved.path, false, &parsed.positionals).is_some()
    {
        return Ok(None);
    }
    validate_positionals(resolved.path, &parsed.positionals)?;

    let mut command = command();
    let mut route = Vec::new();
    let mut leaf = &command;
    let components: Vec<_> = resolved.path.split_whitespace().collect();
    for name in &components {
        if let Some(child) = leaf.find_subcommand(name) {
            route.push(*name);
            leaf = child;
        } else {
            break;
        }
    }
    // Flat unit adapters still consume leaf command names as positionals. Find
    // their boundary from the actual typed command tree, never a second catalog.
    let adapter_args: Vec<_> = components[route.len()..]
        .iter()
        .map(|name| OsString::from(*name))
        .collect();
    let declared: Vec<_> = command
        .get_arguments()
        .filter(|arg| arg.is_global_set())
        .chain(leaf.get_arguments())
        .map(|arg| arg.get_id().as_str().to_owned())
        .collect();
    let mut leaf = &mut command;
    for name in &route {
        leaf = leaf
            .find_subcommand_mut(name)
            .expect("inspected command route");
    }
    // A still-unported unit may have metadata-declared flags absent from its
    // flat adapter. Preserve their typed explicit values for that unit's lift.
    for (flag, _) in &parsed.values {
        if matches!(flag.name, "help" | "version") || declared.iter().any(|id| id == flag.name) {
            continue;
        }
        let arg = Arg::new(flag.name).long(flag.name);
        let arg = match flag.kind {
            "bool" => arg.value_parser(value_parser!(bool)),
            "int" => arg.value_parser(value_parser!(i64)),
            _ => arg.value_parser(value_parser!(OsString)),
        };
        *leaf = leaf.clone().arg(arg);
    }
    let mut normalized = vec![OsString::from(ROOT)];
    normalized.extend(route.into_iter().map(OsString::from));
    if resolved.path == "hook export" {
        normalized.push("--resolved-hook-export".into());
    }
    for (flag, value) in parsed.values {
        if !matches!(flag.name, "help" | "version") {
            let mut argument = OsString::from(format!("--{}=", flag.name));
            argument.push(value);
            normalized.push(argument);
        }
    }
    // All original flags have already been consumed. This delimiter preserves
    // literal hyphen arguments, empty strings and raw command tails verbatim.
    normalized.push("--".into());
    normalized.extend(adapter_args);
    normalized.extend(parsed.positionals);
    command
        .try_get_matches_from(normalized)
        .map(Some)
        .map_err(|error| {
            format!("mapping validated arguments to native command: {error}").into_bytes()
        })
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
            let quoted = cronrc_rs::port::native::quote(rune.as_bytes());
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
        cronrc_rs::port::native::quote(name.as_encoded_bytes()),
        cronrc_rs::port::native::quote(full_path.as_bytes())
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

fn history_count(value: &str) -> Result<i64, String> {
    integer_value(value.as_bytes()).map_err(str::to_owned)
}

/// Defines the native units' typed matches. The operational front door applies
/// original parser semantics before passing normalized arguments to this tree.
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
                .arg(
                    Arg::new("port")
                        .long("port")
                        .default_value("8080")
                        .allow_hyphen_values(true)
                        .value_parser(value_parser!(i64)),
                )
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
                // Only operational_matches sets this after Cobra discovery.
                // User flags are validated against metadata before this parser.
                .arg(
                    Arg::new("resolved-hook-export")
                        .long("resolved-hook-export")
                        .hide(true)
                        .action(ArgAction::SetTrue),
                )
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
