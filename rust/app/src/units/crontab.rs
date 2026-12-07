//! Native managed-block preview and serialized system crontab updates.

use std::{
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::ArgMatches;
use crontab_sync_rs::sync;

use crate::{cli, output};

struct Failure {
    bytes: Vec<u8>,
    code: u32,
}
impl From<Vec<u8>> for Failure {
    fn from(bytes: Vec<u8>) -> Self {
        Self { bytes, code: 1 }
    }
}
fn sync_failure(context: &[u8], error: sync::Error) -> Failure {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    let mut code = 1;
    while let Some(current) = source {
        if let Some(error) = current.downcast_ref::<crontab_rs::native::Error>() {
            if let Some(status) = error.status {
                code = match status.code().map(|value| value as u32) {
                    Some(value) if value > 0 => value,
                    _ => {
                        #[cfg(unix)]
                        {
                            status.signal().map_or(1, |signal| 128 + signal as u32)
                        }
                        #[cfg(windows)]
                        {
                            1
                        }
                    }
                };
            }
            break;
        }
        source = current.source();
    }
    Failure {
        bytes: [context, &error.error_bytes()].concat(),
        code,
    }
}

fn system() -> crontab_rs::native::SystemCrontab {
    crontab_rs::native::SystemCrontab {
        environment: std::env::vars_os().collect(),
        // Inherit the actual working directory without requiring getcwd, as
        // exec.Command does. This also works after the directory is unlinked.
        directory: PathBuf::from("."),
    }
}

fn execute(command: &str, matches: &ArgMatches) -> Result<Vec<u8>, Failure> {
    if command == "uninstall" {
        let path = cli::store_path(matches).map_err(|error| error.error_bytes())?;
        sync::uninstall(
            path.parent().unwrap_or(std::path::Path::new(".")),
            &system(),
        )
        .map_err(|error| sync_failure(b"uninstalling crontab block: ", error))?;
        return Ok(if output::agent_mode() {
            b"crontab: uninstalled\n".to_vec()
        } else {
            b"[OK] Removed cron-person managed block from system crontab\n".to_vec()
        });
    }
    let store = cli::get_store(matches).map_err(|error| error.error_bytes())?;
    let executable = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cron-person"));
    let config = cli::config_path(matches).map_err(|error| error.error_bytes())?;
    if command == "sync" {
        config_rs::port::load(&config).map_err(|error| {
            [
                b"fix the configuration before syncing: ".as_slice(),
                &error.error_bytes(),
            ]
            .concat()
        })?;
        if !output::agent_mode() {
            writeln!(io::stdout().lock(), "Installing crontab. On macOS, check the desktop for an approval prompt if this pauses.")
                .map_err(|error| output::write_error("/dev/stdout", error))?;
        }
        let synced = sync::sync(&store, &executable, &config, &system())
            .map_err(|error| sync_failure(b"syncing crontab: ", error))?;
        output::warn_skipped(&synced.skipped);
        return Ok(if output::agent_mode() {
            format!(
                "synced_directories: {}\nskipped_directories: {}\nstatus: success\n",
                synced.scheduled,
                synced.skipped.len()
            )
            .into_bytes()
        } else {
            format!(
                "[OK] Synchronized {} authorized directory task(s) into crontab\n",
                synced.scheduled
            )
            .into_bytes()
        });
    }
    let preview =
        sync::preview(&store, &executable, &config).map_err(|error| error.error_bytes())?;
    output::warn_skipped(&preview.skipped);
    Ok([preview.block.as_slice(), b"\n"].concat())
}

pub fn run(matches: &ArgMatches) -> ExitCode {
    let args: Vec<&OsString> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .collect();
    let supported = matches.get_count("help") == 0
        && args.len() == 1
        && matches!(args[0].to_str(), Some("show" | "sync" | "uninstall"));
    if !supported {
        return output::report_error(
            b"internal error: validated crontab command has no native route",
        );
    }
    let command = args[0].to_string_lossy();
    match execute(&command, matches) {
        Ok(bytes) => output::write_stdout(&bytes),
        Err(error) => {
            let _ = output::report_error(&error.bytes);
            #[cfg(windows)]
            if error.code > u32::from(u8::MAX) {
                std::process::exit(error.code as i32);
            }
            ExitCode::from(error.code as u8)
        }
    }
}
