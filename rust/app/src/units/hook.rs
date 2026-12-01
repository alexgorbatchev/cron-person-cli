//! Native shell generation and export.

#[path = "../../src/units/hook_export.rs"]
mod hook_export;

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

use crate::output;
use clap::ArgMatches;

pub fn run(_command: &str, matches: &ArgMatches) -> ExitCode {
    let args: Vec<&OsString> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .collect();
    if matches.get_count("help") == 0 && matches.get_flag("resolved-hook-export") {
        return hook_export::run(matches);
    } else if matches.get_count("help") == 0
        && let [shell] = args.as_slice()
    {
        match hook_rs::port::generate(shell.as_encoded_bytes(), b"cron-person") {
            Ok(script) => return write_script(&script),
            Err(error) => return output::report_error(error.as_bytes()),
        }
    }
    output::report_error(b"internal error: validated hook command has no native route")
}

fn write_script(script: &[u8]) -> ExitCode {
    match io::stdout().lock().write_all(script) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => output::report_error(&output::write_error("/dev/stdout", error)),
    }
}
