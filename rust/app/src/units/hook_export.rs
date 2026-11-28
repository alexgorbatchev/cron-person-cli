//! Load the actual authorization state before evaluating the prompt hook.

use std::{io, process::ExitCode};

use crate::{cli, output};
use clap::ArgMatches;
use hook_export_rs::export::{self, Options};

pub fn run(matches: &ArgMatches) -> ExitCode {
    let store = match cli::get_store(matches) {
        Ok(store) => store,
        Err(error) => return output::report_error(&error.error_bytes()),
    };
    let dir = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(error) => {
            return output::report_error(&export::Error::Discovery(error).error_bytes());
        }
    };
    let home = output::home();
    let options = Options {
        agent: output::agent_mode(),
        home: home.as_deref().map(|value| value.as_encoded_bytes()),
    };
    match export::handle_hook_export(&store, &dir, options, &mut io::stderr().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(export::Error::Writer(error)) => {
            output::report_error(&output::write_error("/dev/stderr", error))
        }
        Err(error) => output::report_error(&error.error_bytes()),
    }
}
