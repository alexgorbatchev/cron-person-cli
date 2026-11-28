use std::ffi::OsString;

use clap::{Arg, ArgAction, Command, value_parser};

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
                .arg(rest()),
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
