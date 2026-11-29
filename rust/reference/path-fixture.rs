//! Preserve raw Unix fixture paths where the filesystem supports them.
use std::{
    ffi::OsString,
    io,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

pub fn create(root: &Path, name: &[u8], create: impl Fn(&Path) -> io::Result<()>) -> PathBuf {
    let raw = root.join(OsString::from_vec(name.to_vec()));
    match create(&raw) {
        Ok(()) => raw,
        // APFS rejects invalid UTF-8 names with Darwin EILSEQ (92). Keep the
        // native I/O assertions using Unicode, and report the raw-name limit.
        Err(error) if cfg!(target_os = "macos") && error.raw_os_error() == Some(92) => {
            eprintln!("raw filename creation unavailable: {error}; using a Unicode fixture");
            let path = root.join(String::from_utf8_lossy(name).replace('\u{fffd}', "雪"));
            create(&path).expect("Unicode filename fixture");
            path
        }
        Err(error) => panic!("creating native filename fixture: {error}"),
    }
}
