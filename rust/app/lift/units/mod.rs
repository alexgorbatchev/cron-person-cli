//! Native application routing, including nested task commands.

use std::process::ExitCode;

use clap::ArgMatches;

#[path = "../../src/units/attachment.rs"]
mod attachment;
#[path = "../../src/units/crontab.rs"]
mod crontab;
#[path = "../../src/units/dashboard.rs"]
mod dashboard;
#[path = "../../src/units/execution.rs"]
mod execution;
#[path = "../../src/units/history.rs"]
mod history;
#[path = "../../src/units/hook.rs"]
mod hook;
#[path = "../../src/units/inspection.rs"]
mod inspection;
#[path = "../../src/units/store.rs"]
mod store;

pub fn dispatch(command: &str, matches: &ArgMatches) -> Option<ExitCode> {
    match command {
        "exec" => Some(execution::run(matches)),
        "dashboard" => Some(dashboard::run(matches)),
        "task" if matches.subcommand().is_some_and(|(name, _)| name == "run") => {
            let (_, sub) = matches.subcommand()?;
            Some(attachment::run(sub))
        }
        "task"
            if matches
                .subcommand()
                .is_some_and(|(name, _)| matches!(name, "history" | "log")) =>
        {
            let (name, sub) = matches.subcommand()?;
            Some(history::run(name, sub))
        }
        "crontab" => Some(crontab::run(matches)),
        "hook" => Some(hook::run(command, matches)),
        "dir" | "allow" | "deny" => Some(store::run(command, matches)),
        "status" | "task" => Some(inspection::run(command, matches)),
        _ => None,
    }
}
