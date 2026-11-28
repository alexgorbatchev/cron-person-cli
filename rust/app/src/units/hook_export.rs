//! Load the actual authorization state before evaluating the prompt hook.

use std::{io, path::Path, process::ExitCode};

use clap::ArgMatches;
use hook_export_rs::export::{self, Options};
use store_rs::store::{self, Store};

use crate::output;

fn get_store(matches: &ArgMatches) -> store::Result<Store> {
    let path = match matches.get_one::<std::ffi::OsString>("store") {
        Some(path) if !path.is_empty() => Path::new(path).to_owned(),
        _ => store::default_store_path().map_err(|error| {
            store::Error::Context("resolving store path".into(), Box::new(error))
        })?,
    };
    Store::new(store::absolute(&path)?)
}

pub fn run(matches: &ArgMatches) -> ExitCode {
    let store = match get_store(matches) {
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
