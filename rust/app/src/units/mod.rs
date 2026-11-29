//! Application routing adapted from rust-anything's front door.
//!
//! Nested task routes are maintained here; a future app-wire operation must
//! preserve them when reconciling the migration manifest.

use std::process::ExitCode;

use clap::ArgMatches;

mod attachment;
mod crontab;
mod dashboard;
mod execution;
mod history;
mod hook;
mod inspection;
mod store;

/// `RUST_ANYTHING_UNIT_<NAME>=original` sends that unit back to the original.
fn sent_to_original(unit: &str) -> bool {
    std::env::var(format!("RUST_ANYTHING_UNIT_{unit}")).is_ok_and(|v| v == "original")
}

pub fn dispatch(command: &str, matches: &ArgMatches) -> Option<ExitCode> {
    match command {
        "exec" if !sent_to_original("EXECUTION") => Some(execution::run(matches)),
        "dashboard" if !sent_to_original("DASHBOARD") => Some(dashboard::run(matches)),
        "task"
            if matches.subcommand().is_some_and(|(name, _)| name == "run")
                && !sent_to_original("ATTACHMENT") =>
        {
            let (_, sub) = matches.subcommand()?;
            Some(attachment::run(sub))
        }
        "task"
            if matches
                .subcommand()
                .is_some_and(|(name, _)| matches!(name, "history" | "log"))
                && !sent_to_original("HISTORY") =>
        {
            if matches.get_count("help") != 0
                || matches.get_many::<std::ffi::OsString>("limit").is_some()
                || matches.get_many::<std::ffi::OsString>("tail").is_some()
            {
                return None;
            }
            let (name, sub) = matches.subcommand()?;
            Some(history::run(name, sub))
        }
        "crontab" if !sent_to_original("CRONTAB") => Some(crontab::run(matches)),
        "hook" if !sent_to_original("HOOK") => Some(hook::run(command, matches)),
        "dir" | "allow" | "deny" if !sent_to_original("STORE") => {
            Some(store::run(command, matches))
        }
        "status" | "task" if !sent_to_original("INSPECTION") => {
            Some(inspection::run(command, matches))
        }
        _ => None,
    }
}
