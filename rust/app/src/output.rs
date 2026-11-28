//! Process output and diagnostics share the original CLI's formatting and signals.

use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

pub fn agent_mode() -> bool {
    matches!(
        std::env::var("AGENT")
            .unwrap_or_default()
            .trim()
            .to_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}

pub fn home() -> Option<OsString> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|value| !value.is_empty())
}

pub fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        path.as_os_str().as_encoded_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}

pub fn display_path(path: &Path) -> Vec<u8> {
    display_rs::port::path(
        &path_bytes(path),
        home().as_deref().map(|h| h.as_encoded_bytes()),
    )
}

pub fn display_error(error: &[u8]) -> Vec<u8> {
    display_rs::port::error_text(error, home().as_deref().map(|h| h.as_encoded_bytes()))
}

pub fn single_line(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .flat_map(|byte| match byte {
            b'\r' => b"\\r".as_slice(),
            b'\n' => b"\\n",
            0 => b"\\x00",
            _ => std::slice::from_ref(byte),
        })
        .copied()
        .collect()
}

pub fn warn_skipped(skipped: &[store_rs::store::Skipped]) {
    for dir in skipped {
        warning(&single_line(
            &[
                b"skipped ".as_slice(),
                &display_path(&dir.record.dir),
                b": ",
                &display_error(&dir.problem.error_bytes()),
            ]
            .concat(),
        ));
    }
}

pub fn warning(message: &[u8]) {
    let prefix: &[u8] = if agent_mode() { b"WARN: " } else { b"[WARN] " };
    if let Err(error) = io::stderr()
        .lock()
        .write_all(&[prefix, message, b"\n"].concat())
    {
        propagate_broken_pipe(&error);
    }
}

pub fn propagate_broken_pipe(error: &io::Error) {
    #[cfg(unix)]
    if error.kind() == io::ErrorKind::BrokenPipe {
        // Go terminates on a failed write to the process's stdout or stderr pipe.
        // SAFETY: SIG_DFL is a valid disposition. No handler or borrowed state is
        // installed; SIGPIPE deliberately terminates this process.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::raise(libc::SIGPIPE);
        }
        std::process::exit(141);
    }
    #[cfg(not(unix))]
    let _ = error;
}

pub fn write_error(path: &str, error: io::Error) -> Vec<u8> {
    propagate_broken_pipe(&error);
    filelock_rs::filelock::Error::Path {
        operation: "write",
        path: path.into(),
        error: Box::new(filelock_rs::filelock::Error::Os(error)),
    }
    .error_bytes()
}

pub fn report_error(error: &[u8]) -> ExitCode {
    let home = home();
    let error =
        display_rs::port::error_text(error, home.as_deref().map(|value| value.as_encoded_bytes()));
    let prefix: &[u8] = if agent_mode() { b"ERR: " } else { b"[ERROR] " };
    let line = [prefix, &error, b"\n"].concat();
    if let Err(error) = io::stderr().lock().write_all(&line) {
        propagate_broken_pipe(&error);
    }
    ExitCode::FAILURE
}

pub fn write_stdout(bytes: &[u8]) -> ExitCode {
    match io::stdout().lock().write_all(bytes) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => report_error(&write_error("/dev/stdout", error)),
    }
}
