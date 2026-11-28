//! Native shell generation and export. Help and unported argument forms use Go.

#[path = "hook_export.rs"]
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
    if matches.get_count("help") == 0
        && matches!(args.as_slice(), [export] | [export, _] if export.as_os_str() == "export")
        && !std::env::var("RUST_ANYTHING_UNIT_HOOK_EXPORT").is_ok_and(|v| v == "original")
    {
        return hook_export::run(matches);
    }
    if matches.get_count("help") == 0
        && let [shell] = args.as_slice()
        && let Some(shell @ ("bash" | "zsh" | "fish")) = shell.to_str()
    {
        match hook_rs::port::generate(shell.as_bytes(), b"cron-person") {
            Ok(script) => return write_script(&script),
            Err(error) => return output::report_error(error.as_bytes()),
        }
    }
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    crate::original::run(&argv)
}

fn write_script(script: &[u8]) -> ExitCode {
    match io::stdout().lock().write_all(script) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => output::report_error(&output::write_error("/dev/stdout", error)),
    }
}
