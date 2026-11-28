//! Small native filesystem boundary, including Go-compatible Windows sharing.
use crate::history::{Error, GoString, Result};
use filelock_rs::filelock::LockFile;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) fn path(s: &GoString) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(s.as_bytes()))
    }
    #[cfg(windows)]
    {
        PathBuf::from(s.text())
    }
}
pub(crate) fn bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}
pub(crate) fn label(op: &[u8], path: &Path) -> Vec<u8> {
    [op, b" ", &bytes(path)].concat()
}
pub(crate) enum Open {
    Read,
    Probe,
    Output,
    Lock,
    Temp,
}
pub(crate) fn open(path: &Path, kind: Open) -> Result<File> {
    let mut options = OpenOptions::new();
    match kind {
        Open::Read => {
            options.read(true);
        }
        Open::Probe => {
            options.read(true).write(true);
        }
        Open::Output => {
            options.write(true).create_new(true);
        }
        Open::Lock | Open::Temp => {
            options.read(true).write(true).create_new(true);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    options.open(path).map_err(|e| Error::io(e, "open", path))
}
pub(crate) fn mkdir_all(path: &Path) -> Result<()> {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_dir() {
            return Ok(());
        }
        return Err(Error::io(
            io::Error::from(io::ErrorKind::NotADirectory),
            "mkdir",
            path,
        ));
    }
    if let Some(parent) = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty() && *p != path)
    {
        mkdir_all(parent)?;
    }
    match mkdir(path) {
        Err(_) if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) => Ok(()),
        result => result,
    }
}
pub(crate) fn mkdir(path: &Path) -> Result<()> {
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .map_err(|e| Error::io(e, "mkdir", path))
}
pub(crate) fn read_dir(path: &Path) -> Result<Vec<(GoString, bool)>> {
    let entries = fs::read_dir(path).map_err(|e| Error::io(e, "open", path))?;
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(e, "readdirent", path))?;
        let ty = entry
            .file_type()
            .map_err(|e| Error::io(e, "lstat", &entry.path()))?;
        out.push((GoString(bytes(Path::new(&entry.file_name()))), ty.is_dir()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}
pub(crate) fn read_json(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut file = open(path, Open::Read).map_err(|e| e.context(label(b"reading", path)))?;
    let mut out = Vec::new();
    file.read_to_end(&mut out)
        .map_err(|e| Error::io(e, "read", path).context(label(b"reading", path)))?;
    Ok(out)
}
pub(crate) struct OutputReader {
    file: File,
    path: PathBuf,
}
pub(crate) fn read_output(path: &Path) -> Result<OutputReader> {
    Ok(OutputReader {
        file: open(path, Open::Read)?,
        path: path.into(),
    })
}
impl Read for OutputReader {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.file.read(bytes) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                result => {
                    return result.map_err(|e| io::Error::other(Error::io(e, "read", &self.path)));
                }
            }
        }
    }
}
pub(crate) fn write_json(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = None;
    let mut temporary = PathBuf::new();
    for _ in 0..10000 {
        let mut random = [0u8; 4];
        getrandom::fill(&mut random)
            .map_err(|e| Error::new(e.to_string()).context(label(b"writing", path)))?;
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{}.tmp", u32::from_ne_bytes(random)));
        temporary = dir.join(name);
        match open(&temporary, Open::Temp) {
            Ok(f) => {
                file = Some(LockFile::from_file(f, &temporary));
                break;
            }
            Err(e) if e.exists => continue,
            Err(e) => return Err(e.context(label(b"writing", path))),
        }
    }
    let mut file = file.ok_or_else(|| {
        let pattern = dir.join(format!(
            "{}.*.tmp",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        Error::io(
            io::Error::from(io::ErrorKind::AlreadyExists),
            "createtemp",
            &pattern,
        )
        .context(label(b"writing", path))
    })?;
    let written = file
        .file()
        .expect("new file")
        .write_all(data)
        .map_err(|e| Error::io(e, "write", &temporary));
    let closed = file.close().map_err(Error::lock);
    if let Some(e) = Error::join(written.err().into_iter().chain(closed.err())) {
        let _ = fs::remove_file(&temporary);
        return Err(e.context(label(b"writing", path)));
    }
    if let Err(e) = replace(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(e.context(label(b"committing", path)));
    }
    Ok(())
}
fn rename_error(e: std::io::Error, src: &Path, dst: &Path) -> Error {
    Error::new(
        [
            b"rename ".as_slice(),
            &bytes(src),
            b" ",
            &bytes(dst),
            b": ",
            &filelock_rs::filelock::Error::Os(e).error_bytes(),
        ]
        .concat(),
    )
}
#[cfg(unix)]
fn replace(src: &Path, dst: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    if let Ok(destination) = fs::symlink_metadata(dst)
        && destination.is_dir()
    {
        let source = fs::symlink_metadata(src).map_err(|e| rename_error(e, src, dst))?;
        if src.as_os_str() == dst.as_os_str()
            || source.dev() != destination.dev()
            || source.ino() != destination.ino()
        {
            return Err(rename_error(
                io::Error::from_raw_os_error(libc::EEXIST),
                src,
                dst,
            ));
        }
    }
    loop {
        match fs::rename(src, dst) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => return result.map_err(|e| rename_error(e, src, dst)),
        }
    }
}
#[cfg(windows)]
fn replace(src: &Path, dst: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};
    let source: Vec<_> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<_> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut last = None;
    for _ in 0..50 {
        // SAFETY: both pointers reference NUL-terminated UTF-16 owned for this call.
        if unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING,
            )
        } != 0
        {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        let retry = matches!(error.raw_os_error(), Some(5 | 32));
        last = Some(rename_error(error, src, dst));
        if !retry {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Err(last.expect("at least one attempt"))
}
#[cfg(unix)]
pub(crate) use crate::removal::remove_all;
#[cfg(windows)]
pub(crate) fn remove_all(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(e, "lstat", path)),
        Ok(m) => {
            let operation = if m.is_dir() { "unlinkat" } else { "remove" };
            let result = if m.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            result
                .or_else(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        Ok(())
                    } else {
                        Err(e)
                    }
                })
                .map_err(|e| Error::io(e, operation, path))
        }
    }
}
pub(crate) fn dir_size(path: &Path) -> Result<i64> {
    let entries = fs::read_dir(path).map_err(|e| Error::io(e, "open", path))?;
    let mut size = 0i64;
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(e, "readdirent", path))?;
        match fs::symlink_metadata(entry.path()) {
            Ok(m) => size = size.wrapping_add(m.len() as i64),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => {
                return Err(
                    Error::io(e, "lstat", &entry.path()).context(label(b"measuring run", path))
                );
            }
        }
    }
    Ok(size)
}
pub(crate) fn safe_id(id: &GoString) -> bool {
    !id.0.contains(&b'/') && {
        #[cfg(windows)]
        {
            !id.0.contains(&b'\\') && !id.0.contains(&b':')
        }
        #[cfg(unix)]
        {
            true
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/platform_internals.rs"]
mod tests;
