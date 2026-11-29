mod build_metadata;
mod cli;
mod completion;
mod help;
mod original;
mod output;
mod units;

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

// The build script preserves the original unversioned default unless the
// candidate build helper explicitly supplies a release/development version.
const VERSION: &str = env!("CRON_PERSON_BUILD_VERSION");

fn main() -> ExitCode {
    build_metadata::retain();
    original::report_fallbacks();
    let argv: Vec<OsString> = std::env::args_os().collect();
    if !std::env::var("RUST_ANYTHING_UNIT_HELP").is_ok_and(|value| value == "original") {
        match cli::help_request(&argv[1..]) {
            Ok(Some(request)) => return metadata(&request),
            Err(error) => return output::report_error(&error),
            Ok(None) => {}
        }
    }
    if let Some(code) = completion::dispatch(&argv[1..], VERSION) {
        return code;
    }
    match cli::operational_matches(&argv[1..]) {
        Ok(Some(matches)) => {
            let (command, sub) = matches.subcommand().unwrap_or((cli::ROOT, &matches));
            if let Some(code) = units::dispatch(command, sub) {
                return code;
            }
        }
        Err(error) => return output::report_error(&error),
        Ok(None) => {}
    }
    original::run(&argv[1..])
}

fn metadata(request: &help::Request) -> ExitCode {
    let result = help::write(
        request,
        help::Options::detect(output::agent_mode()),
        &mut io::stdout().lock(),
    );
    if let Err(error) = result {
        let error = output::write_error("/dev/stdout", error);
        if *request == help::Request::Skill {
            return output::report_error(&[b"writing the skill: ".as_slice(), &error].concat());
        }
        // Cobra's HelpFunc prints its writer error bare and returns success.
        if let Err(error) = io::stderr()
            .lock()
            .write_all(&[error, b"\n".to_vec()].concat())
        {
            output::propagate_broken_pipe(&error);
        }
    }
    ExitCode::SUCCESS
}
