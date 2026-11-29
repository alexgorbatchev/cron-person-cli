//! Native integration; byte identity and typed error sources survive the boundary.
#![forbid(unsafe_code)]

use cronrc_rs::port::native::Task;
use crontab_rs::native;
use filelock_rs::filelock;
use std::{
    error, fmt, io,
    path::{Path, PathBuf},
};
use store_rs::store::{self, Directory, Skipped, Store};

#[derive(Debug)]
pub enum Error {
    Message(Vec<u8>),
    Store(store::Error),
    Lock(filelock::ReleaseError),
    Io(filelock::Error),
    Crontab(native::Error),
    Context(String, Box<Error>),
}
impl Error {
    pub fn error_bytes(&self) -> Vec<u8> {
        match self {
            Self::Message(bytes) => bytes.clone(),
            Self::Store(error) => error.error_bytes(),
            Self::Lock(error) => error.error_bytes(),
            Self::Io(error) => error.error_bytes(),
            Self::Crontab(error) => error.bytes.clone(),
            Self::Context(context, error) => {
                [context.as_bytes(), b": ", &error.error_bytes()].concat()
            }
        }
    }
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Store(error) => error.raw_os_error(),
            Self::Lock(error) => error.0.iter().find_map(filelock::Error::raw_os_error),
            Self::Io(error) => error.raw_os_error(),
            Self::Crontab(error) => error.source.as_ref().and_then(io::Error::raw_os_error),
            Self::Context(_, error) => error.raw_os_error(),
            Self::Message(_) => None,
        }
    }
    fn context(self, context: impl Into<String>) -> Self {
        Self::Context(context.into(), Box::new(self))
    }
    fn message(message: impl AsRef<[u8]>) -> Self {
        Self::Message(message.as_ref().to_vec())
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
            Self::Store(error) => Some(error),
            Self::Lock(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Crontab(error) => Some(error),
            Self::Context(_, error) => Some(error.as_ref()),
            Self::Message(_) => None,
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

/// Fixed invocation paths: generated jobs do not inherit CLI environment settings.
#[derive(Clone, Copy, Debug)]
pub struct Invocation<'a> {
    pub bin: &'a Path,
    pub store: &'a Path,
    pub config: &'a Path,
}
fn path_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}
fn blank(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|text| text.chars().all(char::is_whitespace))
}
fn unsafe_entry(bytes: &[u8]) -> bool {
    bytes.iter().any(|byte| matches!(byte, 0 | b'\r' | b'\n'))
}
fn abs_required(path: &Path, name: &'static str) -> Result<PathBuf> {
    if blank(path_bytes(path)) {
        return Err(Error::message(format!("{name} path cannot be empty")));
    }
    store::absolute(path).map_err(|error| Error::Store(error).context(format!("resolving {name}")))
}

/// Keep one shell argument through cron's percent/backslash preprocessing.
pub fn quote_cron_arg(value: &[u8]) -> Vec<u8> {
    let mut output = vec![b'\''];
    let mut previous_backslash = false;
    for byte in value {
        match byte {
            b'\'' => {
                output.extend_from_slice(b"'\"'\"'");
                previous_backslash = false;
            }
            b'%' => {
                output.extend_from_slice(b"'\\%'");
                previous_backslash = false;
            }
            b'\\' => {
                if previous_backslash {
                    output.extend_from_slice(b"''");
                }
                output.push(*byte);
                previous_backslash = true;
            }
            _ => {
                output.push(*byte);
                previous_backslash = false;
            }
        }
    }
    output.push(b'\'');
    output
}

/// Render approved parsed snapshots without reading the files again.
pub fn generate_block(directories: &[Directory], invocation: Invocation<'_>) -> Result<Vec<u8>> {
    generate_with_bin(
        directories,
        path_bytes(invocation.bin),
        invocation.store,
        invocation.config,
    )
}
fn generate_with_bin(
    directories: &[Directory],
    bin: &[u8],
    store: &Path,
    config: &Path,
) -> Result<Vec<u8>> {
    let directories: Vec<_> = directories
        .iter()
        .map(|directory| BlockDirectory {
            dir: path_bytes(&directory.record.dir),
            path: path_bytes(&directory.record.path),
            tasks: &directory.file.tasks,
        })
        .collect();
    generate_block_bytes(&directories, bin, store, config)
}

/// Parsed scheduling data before it crosses a filesystem encoding boundary.
pub struct BlockDirectory<'a> {
    pub dir: &'a [u8],
    pub path: &'a [u8],
    pub tasks: &'a [Task],
}

/// Render raw snapshot bytes, preserving command and diagnostic bytes on every host.
pub fn generate_block_bytes(
    directories: &[BlockDirectory<'_>],
    bin: &[u8],
    store: &Path,
    config: &Path,
) -> Result<Vec<u8>> {
    let store = abs_required(store, "authorization store")?;
    let config = abs_required(config, "configuration file")?;
    let executable;
    let bin = if bin.is_empty() {
        executable = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cron-person"));
        path_bytes(&executable)
    } else {
        bin
    };
    if [bin, path_bytes(&store), path_bytes(&config)]
        .iter()
        .any(|path| unsafe_entry(path))
    {
        return Err(Error::message(
            "executable, store, and configuration paths must not contain line breaks or NUL",
        ));
    }
    let mut output = [native::BLOCK_START, b"\n"].concat();
    for directory in directories {
        let dir = directory.dir;
        if blank(dir) || unsafe_entry(dir) {
            return Err(Error::message(
                "directory path must not be empty or contain line breaks or NUL",
            ));
        }
        if directory.tasks.is_empty() {
            continue;
        }
        output.extend_from_slice(b"# Directory: ");
        output.extend_from_slice(dir);
        output.push(b'\n');
        for task in directory.tasks {
            if unsafe_entry(&task.schedule) || unsafe_entry(&task.command) {
                return Err(Error::message(
                    [
                        b"task in ".as_slice(),
                        directory.path,
                        b" must not contain line breaks or NUL",
                    ]
                    .concat(),
                ));
            }
            for bytes in [
                task.schedule.as_slice(),
                b" ",
                &quote_cron_arg(bin),
                b" --store ",
                &quote_cron_arg(path_bytes(&store)),
                b" --config ",
                &quote_cron_arg(path_bytes(&config)),
                b" exec ",
                &quote_cron_arg(dir),
                b" -- ",
                &quote_cron_arg(&task.command),
                b"\n",
            ] {
                output.extend_from_slice(bytes);
            }
        }
    }
    output.extend_from_slice(native::BLOCK_END);
    Ok(output)
}

#[derive(Debug)]
pub struct Preview {
    pub block: Vec<u8>,
    pub scheduled: usize,
    pub skipped: Vec<Skipped>,
}
pub fn preview(store: &Store, bin: &Path, config: &Path) -> Result<Preview> {
    preview_bytes(store, path_bytes(bin), config)
}
/// Preview a command byte string before any Windows filesystem encoding boundary.
pub fn preview_bytes(store: &Store, bin: &[u8], config: &Path) -> Result<Preview> {
    let (ready, skipped) = store.schedulable().map_err(Error::Store)?;
    let block = generate_with_bin(&ready, bin, store.path(), config)
        .map_err(|error| error.context("generating managed crontab block"))?;
    Ok(Preview {
        block,
        scheduled: ready.len(),
        skipped,
    })
}

#[cfg(unix)]
fn mkdir_all(path: &Path) -> std::result::Result<(), filelock::Error> {
    use std::{
        ffi::OsStr,
        fs,
        os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    };
    let at = |error: io::Error| filelock::Error::Path {
        operation: "mkdir",
        path: path.into(),
        error: Box::new(error.into()),
    };
    if let Ok(metadata) = fs::metadata(path) {
        return if metadata.is_dir() {
            Ok(())
        } else {
            Err(at(io::Error::from_raw_os_error(20)))
        };
    }
    // Go recurses before mkdir and returns the first failing ancestor's path.
    // Path::parent normalizes trailing dots/slashes, which changes those errors.
    let bytes = path_bytes(path);
    let end = bytes
        .iter()
        .rposition(|byte| *byte != b'/')
        .map_or(0, |at| at + 1);
    if let Some(at) = bytes[..end].iter().rposition(|byte| *byte == b'/')
        && at > 0
    {
        mkdir_all(Path::new(OsStr::from_bytes(&bytes[..at])))?;
    }
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o755);
    let created = if bytes.contains(&0) {
        Err(io::Error::from_raw_os_error(22))
    } else {
        builder.create(path)
    };
    created
        .or_else(|error| {
            if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                Ok(())
            } else {
                Err(error)
            }
        })
        .map_err(at)
}
#[cfg(windows)]
fn mkdir_all(path: &Path) -> std::result::Result<(), filelock::Error> {
    let at = |error: io::Error| filelock::Error::Path {
        operation: "mkdir",
        path: path.into(),
        error: Box::new(error.into()),
    };
    if let Ok(metadata) = std::fs::metadata(path) {
        return if metadata.is_dir() {
            Ok(())
        } else {
            // Go's Windows syscall.ENOTDIR aliases ERROR_PATH_NOT_FOUND.
            Err(at(io::Error::from_raw_os_error(3)))
        };
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && parent != path
    {
        mkdir_all(parent)?;
    }
    std::fs::create_dir(path)
        .or_else(|error| {
            if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                Ok(())
            } else {
                Err(error)
            }
        })
        .map_err(at)
}
fn lock_updates(state_dir: &Path) -> Result<filelock::PathLock> {
    mkdir_all(state_dir).map_err(|error| Error::Io(error).context("locking crontab updates"))?;
    filelock::lock_path(state_dir.join("crontab.lock"))
        .map_err(|error| Error::Lock(error).context("locking crontab updates"))
}

#[derive(Debug)]
pub struct Synced {
    pub scheduled: usize,
    pub skipped: Vec<Skipped>,
}
/// Serialize snapshot selection, read, merge and install using the stable state lock.
pub fn sync(
    store: &Store,
    bin: &Path,
    config: &Path,
    system: &native::SystemCrontab,
) -> Result<Synced> {
    let state_dir = store.path().parent().unwrap_or(Path::new("."));
    let _lock = lock_updates(state_dir)?;
    let preview = preview(store, bin, config)?;
    let existing = system.read().map_err(Error::Crontab)?;
    let updated = native::merge_crontab(&existing, &preview.block).map_err(Error::Crontab)?;
    system.write(&updated).map_err(Error::Crontab)?;
    Ok(Synced {
        scheduled: preview.scheduled,
        skipped: preview.skipped,
    })
}
/// Removing installed entries needs no readable authorization database.
pub fn uninstall(state_dir: &Path, system: &native::SystemCrontab) -> Result<()> {
    let _lock = lock_updates(state_dir)?;
    let existing = system.read().map_err(Error::Crontab)?;
    let cleaned = native::remove_block(&existing).map_err(Error::Crontab)?;
    system.write(&cleaned).map_err(Error::Crontab)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_snapshots_preserve_non_unicode_bytes_and_error_paths() {
        let root = tempfile::tempdir().expect("fixture");
        let state = root.path().join("allowed.json");
        let config = root.path().join("config.json");
        let mut tasks = vec![Task {
            line_number: 1,
            schedule: b"@daily".to_vec(),
            command: b"echo raw-\xff".to_vec(),
            raw: Vec::new(),
        }];
        let block = generate_block_bytes(
            &[BlockDirectory {
                dir: b"app-\xff",
                path: b"raw-\xff.cronrc",
                tasks: &tasks,
            }],
            b"tool-\xff",
            &state,
            &config,
        )
        .expect("byte-preserving block");
        for bytes in [b"app-\xff".as_slice(), b"echo raw-\xff", b"tool-\xff"] {
            assert!(block.windows(bytes.len()).any(|part| part == bytes));
        }
        tasks[0].command.push(b'\n');
        let error = generate_block_bytes(
            &[BlockDirectory {
                dir: b"app",
                path: b"raw-\xff.cronrc",
                tasks: &tasks,
            }],
            b"tool",
            &state,
            &config,
        )
        .expect_err("reject task containing line breaks");
        assert_eq!(
            error.error_bytes(),
            b"task in raw-\xff.cronrc must not contain line breaks or NUL"
        );
    }
}
