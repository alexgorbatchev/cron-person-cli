//! Windows os/exec lookup: inherited PATH/PATHEXT, then Cmd.Dir extensions.
use crate::runner::{Error, allow_relative_shell, bytes};
use cronrc_rs::port::native;
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

fn failure(shell: &OsStr, reason: &str) -> Error {
    Error::message(format!("exec: {}: {reason}", native::quote(&bytes(shell))).into_bytes())
}
fn extensions() -> Vec<String> {
    let raw = std::env::var("PATHEXT").unwrap_or_default();
    if raw.is_empty() {
        return [".com", ".exe", ".bat", ".cmd"].map(str::to_owned).to_vec();
    }
    raw.split(';')
        .filter(|s| !s.is_empty())
        .map(|s| {
            let s = s.to_lowercase();
            if s.starts_with('.') {
                s
            } else {
                format!(".{s}")
            }
        })
        .collect()
}
fn find(path: &Path, exts: &[String]) -> Option<PathBuf> {
    let exists = |p: &Path| p.metadata().is_ok_and(|m| !m.is_dir());
    if (exts.is_empty() || path.extension().is_some()) && exists(path) {
        return Some(path.into());
    }
    exts.iter().find_map(|ext| {
        let mut p = path.as_os_str().to_os_string();
        p.push(ext);
        exists(Path::new(&p)).then(|| p.into())
    })
}
fn identity(path: &Path) -> std::io::Result<(u32, u32, u32)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        GetFileInformationByHandle,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the file owns a live handle; info is writable and read only after
    // a successful call initializes the complete structure.
    unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let i = info.assume_init();
        Ok((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
    }
}
pub(crate) fn resolve(shell: &OsStr, dir: &Path) -> Result<OsString, Error> {
    let exts = extensions();
    let text = shell.to_string_lossy();
    if ["", ".", ".."].contains(&text.as_ref()) {
        return Err(failure(shell, "executable file not found in %PATH%"));
    }
    let path = Path::new(shell);
    let direct = text.contains([':', '/', '\\']);
    if direct {
        if path.extension().is_some_and(|e| {
            exts.iter().any(|s| {
                e.to_string_lossy()
                    .eq_ignore_ascii_case(s.trim_start_matches('.'))
            })
        }) {
            return Ok(shell.into());
        }
        let resolved = find(&dir.join(path), &exts).ok_or_else(|| {
            failure(
                shell,
                if path.extension().is_some() {
                    "file does not exist"
                } else {
                    "executable file not found in %PATH%"
                },
            )
        })?;
        // Only the extension changes. Keep the requested relative path so the
        // process API resolves drive-relative paths using the task directory.
        let prefix = dir.join(path);
        let mut answer = shell.to_os_string();
        answer.push(
            resolved
                .as_os_str()
                .to_string_lossy()
                .strip_prefix(prefix.as_os_str().to_string_lossy().as_ref())
                .unwrap_or_default(),
        );
        return Ok(answer);
    }
    let allow = allow_relative_shell();
    let mut dot = if std::env::var_os("NoDefaultCurrentDirectoryInExePath").is_none() {
        find(path, &exts)
    } else {
        None
    };
    if allow && let Some(p) = dot.take() {
        return Ok(p.into_os_string());
    }
    for entry in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        if entry.as_os_str().is_empty() {
            continue;
        }
        let Some(found) = find(&entry.join(path), &exts) else {
            continue;
        };
        if let Some(d) = &dot {
            match (identity(d), identity(&found)) {
                (Ok(a), Ok(b)) if a == b => (),
                _ => {
                    return Err(failure(
                        shell,
                        "cannot run executable found relative to current directory",
                    ));
                }
            }
        }
        if !found.is_absolute() && !allow {
            dot.get_or_insert(found);
            continue;
        }
        return Ok(found.into_os_string());
    }
    Err(failure(
        shell,
        if dot.is_some() {
            "cannot run executable found relative to current directory"
        } else {
            "executable file not found in %PATH%"
        },
    ))
}
