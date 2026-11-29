//! The production HandleHookExport sequence: discover, inspect, display, write.
#![forbid(unsafe_code)]

use cronrc_rs::port::raw::find_cronrc;
use std::{error, fmt, io, io::Write, path::Path};
use store_rs::store::{self, DirStatus, Store};

/// All environment state is supplied by the caller. `None` means home lookup failed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub agent: bool,
    pub home: Option<&'a [u8]>,
}

/// Errors keep the actual discovery, store or writer failure as their source.
#[derive(Debug)]
pub enum Error {
    Discovery(io::Error),
    Store(store::Error),
    Writer(io::Error),
}

fn io_bytes(e: &io::Error) -> Vec<u8> {
    match e.raw_os_error() {
        Some(code) => {
            filelock_rs::filelock::Error::Os(io::Error::from_raw_os_error(code)).error_bytes()
        }
        None => e.to_string().into_bytes(),
    }
}

impl Error {
    /// Return the underlying diagnostic bytes; Display is lossy for invalid UTF-8.
    pub fn error_bytes(&self) -> Vec<u8> {
        match self {
            Self::Discovery(e) if !cfg!(windows) => [b"getwd: ".as_slice(), &io_bytes(e)].concat(),
            Self::Discovery(e) => io_bytes(e),
            Self::Store(e) => e.error_bytes(),
            Self::Writer(e) => io_bytes(e),
        }
    }
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Discovery(e) | Self::Writer(e) => e.raw_os_error(),
            Self::Store(e) => e.raw_os_error(),
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.error_bytes()))
    }
}
impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Discovery(e) | Self::Writer(e) => Some(e),
            Self::Store(e) => Some(e),
        }
    }
}

/// Warn only for the nearest regular `.cronrc` when unauthorized or changed.
///
/// Reloads the supplied store but never authorizes or persists anything. Returns
/// discovery/status errors before touching the writer. Like Go's Fprintf, makes
/// one write, preserves its error, and does not retry successful short writes.
pub fn handle_hook_export(
    store: &Store,
    dir: &Path,
    options: Options<'_>,
    writer: &mut (impl Write + ?Sized),
) -> Result<(), Error> {
    let Some(found) = find_cronrc(dir).map_err(Error::Discovery)? else {
        return Ok(());
    };
    // A discovered filename always has a directory, including the filesystem root.
    let directory = found.parent().unwrap_or(dir);
    let (status, _) = store.status(directory).map_err(Error::Store)?;
    let (prefix, suffix): (&[u8], &[u8]) = match (status, options.agent) {
        (DirStatus::Unauthorized, true) => (b"WARN: unauthorized .cronrc at ", b"\n"),
        (DirStatus::Changed, true) => (b"WARN: modified .cronrc at ", b"\n"),
        (DirStatus::Unauthorized, false) => (
            b"[WARN] cron-person: unauthorized .cronrc detected at ",
            b" (run 'cron-person allow' to approve)\n",
        ),
        (DirStatus::Changed, false) => (
            b"[WARN] cron-person: modified .cronrc detected at ",
            b" (run 'cron-person allow' to approve changes)\n",
        ),
        _ => return Ok(()),
    };
    let path = display_rs::port::path(found.as_os_str().as_encoded_bytes(), options.home);
    let line = [prefix, &path, suffix].concat();
    writer.write(&line).map(|_| ()).map_err(Error::Writer)
}
