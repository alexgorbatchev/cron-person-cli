//! Native working-directory behavior used by lexical discovery.
use std::{
    env, io,
    path::{Path, PathBuf},
};

pub(crate) fn working_directory() -> io::Result<PathBuf> {
    #[cfg(unix)]
    if let Some(pwd) = env::var_os("PWD")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(dot) = Path::new(".").metadata()
            && pwd
                .metadata()
                .is_ok_and(|m| m.dev() == dot.dev() && m.ino() == dot.ino())
        {
            return Ok(pwd);
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStringExt;
        // Go's Darwin getcwd wrapper can return F_GETPATH's deleted-directory
        // spelling even when libc returns NULL. Preserve that native behavior.
        let mut buffer = [0u8; 1024];
        // SAFETY: writable PATH_MAX buffer, valid for the complete call.
        unsafe {
            libc::getcwd(buffer.as_mut_ptr().cast(), buffer.len());
        }
        if let Some(end) = buffer.iter().position(|&b| b == 0).filter(|&end| end != 0) {
            return Ok(std::ffi::OsString::from_vec(buffer[..end].to_vec()).into());
        }
    }
    env::current_dir()
}
