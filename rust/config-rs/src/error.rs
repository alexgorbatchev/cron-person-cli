use std::{
    fmt, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Error {
    action: &'static str,
    path: PathBuf,
    detail: String,
    source: Option<Box<filelock_rs::filelock::Error>>,
}
impl Error {
    pub(super) fn message(action: &'static str, path: &Path, message: String) -> Self {
        Self {
            action,
            path: path.into(),
            detail: message,
            source: None,
        }
    }
    pub(super) fn reading(path: &Path, operation: &'static str, error: io::Error) -> Self {
        Self {
            source: Some(Box::new(error.into())),
            ..Self::message("reading", path, operation.into())
        }
    }
    /// Preserve Go's raw Unix path bytes at CLI byte-output boundaries.
    pub fn error_bytes(&self) -> Vec<u8> {
        #[cfg(unix)]
        let path = self.path.as_os_str().as_encoded_bytes();
        #[cfg(windows)]
        let text = self.path.to_string_lossy();
        #[cfg(windows)]
        let path = text.as_bytes();
        let prefix = format!("{} config ", self.action);
        let mut bytes = [prefix.as_bytes(), path, b": ", self.detail.as_bytes()].concat();
        if let Some(error) = &self.source {
            bytes.extend([b" ", path, b": ", &error.error_bytes()].concat());
        }
        bytes
    }
}
impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&String::from_utf8_lossy(&self.error_bytes()))
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as _)
    }
}
