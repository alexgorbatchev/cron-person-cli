//! Raw .cronrc reads, lexical discovery and approval hashes.
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::path::Component;
use std::{
    fmt,
    fs::{File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub const MAX_SIZE: usize = 1 << 20;

#[derive(Debug)]
pub enum Error {
    NotRegular,
    TooLarge,
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },
}
impl Error {
    pub fn error_bytes(&self) -> Vec<u8> {
        match self {
            Self::NotRegular => b"not a regular file".to_vec(),
            Self::TooLarge => format!("larger than {MAX_SIZE} bytes").into_bytes(),
            Self::Io {
                operation,
                path,
                source,
            } => {
                let text = source.to_string();
                let text = text.split(" (os error ").next().unwrap_or(&text);
                [
                    operation.as_bytes(),
                    b" ",
                    &path_bytes(path),
                    b": ",
                    if cfg!(windows) {
                        text.to_owned()
                    } else {
                        text.to_lowercase()
                    }
                    .as_bytes(),
                ]
                .concat()
            }
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.error_bytes()))
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub(super) fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        path.as_os_str().as_encoded_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}

/// Hash exactly the supplied bytes without encoding or newline normalization.
pub fn compute_hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn error(operation: &'static str, path: &Path, source: io::Error) -> Error {
    Error::Io {
        operation,
        path: path.to_owned(),
        source,
    }
}
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3);
    }
    options.open(path)
}

/// Follow symlinks, check the opened descriptor, and cap reads without waiting on FIFOs.
pub fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    let file = match open(path) {
        Ok(f) => f,
        Err(e) => {
            if path.metadata().is_ok_and(|m| !m.is_file()) {
                return Err(Error::NotRegular);
            }
            return Err(error("open", path, e));
        }
    };
    if !file
        .metadata()
        .map_err(|e| error("stat", path, e))?
        .is_file()
    {
        return Err(Error::NotRegular);
    }
    let mut data = Vec::new();
    file.take((MAX_SIZE + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|e| error("read", path, e))?;
    if data.len() > MAX_SIZE {
        return Err(Error::TooLarge);
    }
    Ok(data)
}

/// Lexical absolute spelling without resolving symlinks or requiring existence.
pub fn absolute(path: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        if path.as_os_str().as_encoded_bytes().contains(&0) {
            // Go syscall.EINVAL is an application error on Windows.
            return Err(io::Error::from_raw_os_error((1 << 29) + 39));
        }
        // GetFullPathNameW handles drive-relative paths and rejects embedded NUL.
        std::path::absolute(if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        })
    }
    #[cfg(unix)]
    {
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            crate::platform::working_directory()?.join(path)
        };
        let mut clean = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    clean.pop();
                }
                _ => clean.push(part.as_os_str()),
            }
        }
        Ok(clean)
    }
}

/// Find the nearest regular .cronrc, passing over absent and nonregular entries.
pub fn find_cronrc(start: &Path) -> io::Result<Option<PathBuf>> {
    let mut dir = absolute(start)?;
    loop {
        let candidate = dir.join(".cronrc");
        if candidate.metadata().is_ok_and(|m| m.is_file()) {
            return Ok(Some(candidate));
        }
        if !dir.pop() {
            return Ok(None);
        }
    }
}
