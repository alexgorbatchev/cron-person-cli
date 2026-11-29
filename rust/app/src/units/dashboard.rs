//! Bundled local dashboard with the original store, port and interrupt policy.

use std::{io, process::ExitCode};

use clap::ArgMatches;
use dashboard_rs::dashboard::Server;

use crate::{cli, output};

fn os_error(error: io::Error) -> Vec<u8> {
    filelock_rs::filelock::Error::Os(error).error_bytes()
}

#[cfg(unix)]
fn interrupt() -> io::Result<impl Future<Output = ()>> {
    let mut signal = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    Ok(async move {
        signal.recv().await;
    })
}

#[cfg(windows)]
fn interrupt() -> io::Result<impl Future<Output = ()>> {
    let mut signal = tokio::signal::windows::ctrl_c()?;
    let mut control_break = tokio::signal::windows::ctrl_break()?;
    Ok(async move {
        tokio::select! {
            _ = signal.recv() => {},
            _ = control_break.recv() => {},
        }
    })
}

fn execute(matches: &ArgMatches) -> Result<(), Vec<u8>> {
    // Store construction precedes even invalid-port diagnostics in the original.
    let store = cli::get_store(matches).map_err(|error| error.error_bytes())?;
    let port = *matches
        .get_one::<i64>("port")
        .expect("dashboard port default");
    let port = u16::try_from(port)
        .map_err(|_| format!("listen tcp: address {port}: invalid port").into_bytes())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(os_error)?;
    let result = runtime.block_on(async {
        let server = Server::bind(store, port).await.map_err(|error| {
            if error.raw_os_error().is_some() {
                [
                    format!("listen tcp 127.0.0.1:{port}: bind: ").as_bytes(),
                    &os_error(error),
                ]
                .concat()
            } else {
                os_error(error)
            }
        })?;
        // Register before publishing the URL so an immediate Ctrl-C is handled.
        let shutdown = interrupt().map_err(os_error)?;
        server
            .write_url(&mut io::stdout().lock())
            .map_err(|error| output::write_error("/dev/stdout", error))?;
        let address = server.local_addr().map_err(os_error)?;
        server.serve(shutdown).await.map_err(|error| {
            [
                format!("accept tcp {address}: accept: ").as_bytes(),
                &os_error(error),
            ]
            .concat()
        })
    });
    // A store mutation can still be blocked on another process's file lock.
    // Server::serve already bounds graceful shutdown; runtime Drop must not
    // add an unlimited wait for that uncancellable blocking worker afterward.
    runtime.shutdown_timeout(std::time::Duration::ZERO);
    result
}

pub fn run(matches: &ArgMatches) -> ExitCode {
    match execute(matches) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => output::report_error(&error),
    }
}
