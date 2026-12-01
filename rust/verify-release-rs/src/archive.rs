//! Checksum and archive I/O; select the first exact member, without unpacking paths.
use crate::compat;
use crate::compat::Diagnostic;
use crate::gzip_diagnostic::GzipReader;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

pub type Checksums = HashMap<Vec<u8>, Vec<u8>>;

/// A scanner error retains preceding entries; malformed lines discard the map.
pub enum ChecksumRead {
    Complete(Checksums),
    Partial { sums: Checksums, error: Diagnostic },
    Failed(Diagnostic),
}

pub fn checksums(path: &Path) -> Result<Checksums, Diagnostic> {
    match read_checksums(path) {
        ChecksumRead::Complete(sums) => Ok(sums),
        ChecksumRead::Partial { error, .. } | ChecksumRead::Failed(error) => Err(error),
    }
}

pub fn read_checksums(path: &Path) -> ChecksumRead {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => return ChecksumRead::Failed(compat::path_error("open", path, &error)),
    };
    let mut reader = BufReader::new(file);
    let mut sums = HashMap::new();
    loop {
        let mut line = Vec::new();
        // Scanner's maximum token includes the terminating newline.
        let count = match reader.by_ref().take(65536).read_until(b'\n', &mut line) {
            Ok(count) => count,
            Err(error) => {
                return ChecksumRead::Partial {
                    sums,
                    error: compat::io_text(&error),
                };
            }
        };
        if count == 0 {
            break;
        }
        if count == 65536 && !line.ends_with(b"\n") {
            return ChecksumRead::Partial {
                sums,
                error: "bufio.Scanner: token too long".into(),
            };
        }
        if line.ends_with(b"\n") {
            line.pop();
        }
        if line.ends_with(b"\r") {
            line.pop();
        }
        let Some(split) = line.windows(2).position(|bytes| bytes == b"  ") else {
            return ChecksumRead::Failed(
                format!("malformed checksums.txt line {}", compat::quote(&line)).into(),
            );
        };
        sums.insert(line[split + 2..].to_vec(), line[..split].to_vec());
    }
    ChecksumRead::Complete(sums)
}

pub fn sha256(path: &Path) -> Result<String, Diagnostic> {
    let mut file = File::open(path).map_err(|error| compat::path_error("open", path, &error))?;
    let mut digest = Sha256::new();
    let mut bytes = [0; 65536];
    loop {
        let count = file
            .read(&mut bytes)
            .map_err(|error| compat::path_error("read", path, &error))?;
        if count == 0 {
            break;
        }
        digest.update(&bytes[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub fn write_executable(path: &Path, reader: &mut dyn Read) -> Result<(), Diagnostic> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    let mut file = options
        .open(path)
        .map_err(|error| compat::path_error("open", path, &error))?;
    let copied = copy_to(reader, &mut file, path);
    let closed = close(file, path);
    compat::joined(copied.err().into_iter().chain(closed.err()).collect())
}

/// Keep source-reader errors separate from destination File path errors.
pub fn copy_to(reader: &mut dyn Read, file: &mut File, path: &Path) -> Result<u64, Diagnostic> {
    struct Destination<'a> {
        file: &'a mut File,
        path: &'a Path,
    }
    impl Write for Destination<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.file.write(bytes).map_err(|error| {
                std::io::Error::other(compat::path_error("write", self.path, &error))
            })
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }
    std::io::copy(reader, &mut Destination { file, path }).map_err(|error| compat::io_text(&error))
}

// Rust's File drop suppresses close errors. The original verifier returns them.
pub fn close(file: File, path: &Path) -> Result<(), Diagnostic> {
    #[cfg(unix)]
    {
        use std::os::fd::IntoRawFd;
        let fd = file.into_raw_fd();
        // SAFETY: ownership was removed from File and close is called exactly once.
        if unsafe { libc::close(fd) } != 0 {
            return Err(compat::path_error(
                "close",
                path,
                &std::io::Error::last_os_error(),
            ));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        let handle = file.into_raw_handle();
        // SAFETY: this is the owned handle removed from File, closed exactly once.
        if unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) } == 0 {
            return Err(compat::path_error(
                "close",
                path,
                &std::io::Error::last_os_error(),
            ));
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        drop(file);
        let _ = path;
    }
    Ok(())
}

pub fn extract(
    archive: &Path,
    binary: impl AsRef<[u8]>,
    destination: &Path,
) -> Result<(), Diagnostic> {
    let binary = binary.as_ref();
    if let Some(parent) = destination.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(parent)
            .map_err(|error| compat::path_error("mkdir", parent, &error))?;
    }
    let file = File::open(archive).map_err(|error| compat::path_error("open", archive, &error))?;
    if archive.as_os_str().as_encoded_bytes().ends_with(b".zip") {
        let mut zip = zip::unstable::read::ZipIterable::try_new(file, Default::default())
            .map_err(|error| zip_error(&error))?;
        let files = zip.files().map_err(|error| zip_error(&error))?;
        // Go's NewReader reads the complete central directory before selecting
        // the first exact member. Only that member's contents are opened.
        let entries = files
            .by_ref()
            .map(|entry| entry.map(zip::read::OwnedZipFileEntry::from))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| zip_error(&error))?;
        if let Some(entry) = entries.iter().find(|entry| entry.name_raw() == binary) {
            let mut contents = entry
                .as_ref()
                .with_reader(files.reader_mut(), Default::default())
                .map_err(|error| zip_error(&error))?;
            return write_executable(destination, &mut contents);
        }
    } else {
        let mut file = BufReader::new(file);
        if file
            .fill_buf()
            .map_err(|error| compat::path_error("read", archive, &error))?
            .is_empty()
        {
            return Err("EOF".into());
        }
        let mut gzip = GzipReader::new(file);
        // Read enough to distinguish gzip header errors before tar is constructed.
        let mut head = [0; 512];
        let mut length = 0;
        while length < head.len() {
            match gzip.read(&mut head[length..]) {
                Ok(0) => break,
                Ok(count) => length += count,
                Err(error) => return Err(gzip_error(&error)),
            }
        }
        let mut tar = tar::Archive::new(std::io::Cursor::new(&head[..length]).chain(gzip));
        let entries = tar.entries().map_err(|error| tar_error(&error))?;
        for entry in entries {
            let mut entry = entry.map_err(|error| tar_error(&error))?;
            if entry.path_bytes() == binary {
                return write_executable(destination, &mut entry);
            }
        }
    }
    Err(Diagnostic::parts([b"archive lacks ".as_slice(), binary]))
}

fn gzip_error(error: &std::io::Error) -> Diagnostic {
    gzip_diagnostic(error).unwrap_or_else(|| compat::io_text(error))
}
fn gzip_diagnostic(error: &std::io::Error) -> Option<Diagnostic> {
    let mut cause: &(dyn std::error::Error + 'static) = error;
    loop {
        if let Some(error) = cause.downcast_ref::<crate::gzip_diagnostic::GzipError>() {
            return error
                .diagnostic()
                .map(|diagnostic| diagnostic.to_string().into());
        }
        if let Some(error) = cause.downcast_ref::<std::io::Error>()
            && let Some(inner) = error.get_ref()
        {
            cause = inner;
            continue;
        }
        cause = cause.source()?;
    }
}
fn tar_error(error: &std::io::Error) -> Diagnostic {
    if let Some(diagnostic) = gzip_diagnostic(error) {
        diagnostic
    } else if error.kind() == std::io::ErrorKind::UnexpectedEof {
        "unexpected EOF".into()
    } else {
        "archive/tar: invalid tar header".into()
    }
}
fn zip_error(error: &zip::result::ZipError) -> Diagnostic {
    match error {
        zip::result::ZipError::UnsupportedArchive(_) => {
            "zip: unsupported compression algorithm".into()
        }
        zip::result::ZipError::Io(error) => compat::io_text(error),
        _ => "zip: not a valid zip file".into(),
    }
}

#[cfg(test)]
#[path = "../tests/support/archive.rs"]
mod tests;
