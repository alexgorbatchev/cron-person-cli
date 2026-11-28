//! Descriptor-relative Unix RemoveAll: retain the first error while removing
//! accessible siblings, without following directory symlinks during recursion.
use crate::{
    history::{Error, Result},
    platform,
};
use std::{
    ffi::{CStr, CString},
    fs, io,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd},
    path::Path,
};

fn retry(mut call: impl FnMut() -> libc::c_int) -> io::Result<libc::c_int> {
    loop {
        let value = call();
        if value >= 0 {
            return Ok(value);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
fn name(path: &Path) -> io::Result<CString> {
    CString::new(platform::bytes(path)).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}
fn unlink(parent: RawFd, name: &CStr, directory: bool) -> io::Result<()> {
    retry(|| {
        // SAFETY: name is NUL-terminated and parent is an open, borrowed directory fd.
        unsafe {
            libc::unlinkat(
                parent,
                name.as_ptr(),
                if directory { libc::AT_REMOVEDIR } else { 0 },
            )
        }
    })
    .map(|_| ())
}
struct Directory(*mut libc::DIR);
impl Directory {
    fn open(parent: RawFd, name: &CStr) -> io::Result<Self> {
        let fd = retry(|| {
            // SAFETY: name is NUL-terminated; flags create no file and forbid symlinks.
            unsafe {
                libc::openat(
                    parent,
                    name.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            }
        })?;
        // SAFETY: openat returned a new owned descriptor.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: fd is an open directory. fdopendir takes ownership only on success.
        let directory = unsafe { libc::fdopendir(fd.as_raw_fd()) };
        if directory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _ = fd.into_raw_fd();
        Ok(Self(directory))
    }
    fn fd(&self) -> RawFd {
        // SAFETY: this object owns a live DIR until Drop.
        unsafe { libc::dirfd(self.0) }
    }
    fn names(&mut self) -> io::Result<Vec<Vec<u8>>> {
        let mut names = Vec::new();
        while names.len() < 1024 {
            // SAFETY: errno is thread-local; DIR is owned and not shared.
            unsafe {
                *errno() = 0;
            }
            // SAFETY: self.0 is a live DIR, used exclusively by this method.
            let entry = unsafe { libc::readdir(self.0) };
            if entry.is_null() {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(0) {
                    return Err(error);
                }
                break;
            }
            // SAFETY: readdir's entry remains valid until the next call, and
            // d_name is NUL-terminated by libc. Copy before advancing the stream.
            let bytes = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
            if bytes != b"." && bytes != b".." {
                names.push(bytes.to_vec());
            }
        }
        Ok(names)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: the DIR and its fd are uniquely owned and closed exactly once.
        unsafe {
            libc::closedir(self.0);
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "android"))]
fn errno() -> *mut libc::c_int {
    // SAFETY: libc returns the current thread's errno location.
    unsafe { libc::__errno_location() }
}
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
fn errno() -> *mut libc::c_int {
    // SAFETY: libc returns the current thread's errno location.
    unsafe { libc::__error() }
}
fn from(parent: RawFd, base: &Path, full: &Path) -> Result<()> {
    let name = name(base).map_err(|e| Error::io(e, "unlinkat", full))?;
    let original = match unlink(parent, &name, false) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(libc::EISDIR | libc::EPERM | libc::EACCES)
            ) =>
        {
            e
        }
        Err(e) => return Err(Error::io(e, "unlinkat", full)),
    };
    let mut first = None;
    loop {
        let mut directory = match Directory::open(parent, &name) {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) if e.raw_os_error() == Some(libc::ENOTDIR) => {
                return Err(Error::io(original, "unlinkat", full));
            }
            Err(e) => {
                first.get_or_insert_with(|| {
                    Error::io(
                        if e.raw_os_error() == Some(libc::ELOOP) {
                            original
                        } else {
                            e
                        },
                        "openfdat",
                        full,
                    )
                });
                break;
            }
        };
        let count = loop {
            let names = directory
                .names()
                .map_err(|e| Error::io(e, "readdirnames", full))?;
            let count = names.len();
            let mut failures = 0;
            for entry in names {
                let child = platform::path(&entry.into());
                if let Err(e) = from(directory.fd(), &child, &full.join(&child)) {
                    failures += 1;
                    first.get_or_insert(e);
                }
            }
            if failures != 1024 {
                break count;
            }
        };
        if count < 1024 {
            break;
        }
    }
    match unlink(parent, &name, true) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(first.unwrap_or_else(|| Error::io(e, "unlinkat", full))),
    }
}
pub(crate) fn remove_all(path: &Path) -> Result<()> {
    let bytes = platform::bytes(path);
    if bytes.is_empty() {
        return Ok(());
    }
    if bytes == b"." || bytes.ends_with(b"/.") {
        return Err(Error::io(
            io::Error::from_raw_os_error(libc::EINVAL),
            "RemoveAll",
            path,
        ));
    }
    // Keep RemoveAll's cheap file/empty-directory path before opening the parent.
    match fs::remove_file(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => (),
    }
    if fs::remove_dir(path).is_ok() {
        return Ok(());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = match platform::open(parent, platform::Open::Read) {
        Ok(f) => f,
        Err(e) if e.is_missing() => return Ok(()),
        Err(e) => return Err(e),
    };
    let base = path.file_name().map(Path::new).unwrap_or(Path::new("/"));
    from(file.as_raw_fd(), base, path)
}

#[cfg(test)]
#[path = "../tests/support/removal_internals.rs"]
mod tests;
