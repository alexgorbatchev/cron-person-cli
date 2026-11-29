//! Go 1.26.11 Windows executable lookup, adapted to per-invocation options.
//! Derived from src/os/exec/lp_windows.go; see ../NOTICES.md and ../LICENSE-GO.
use crate::native::Error;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::File,
    path::{Path, PathBuf},
};

fn variable<'a>(environment: &'a BTreeMap<OsString, OsString>, name: &str) -> Option<&'a OsStr> {
    environment
        .iter()
        .find(|(key, _)| key.to_string_lossy().eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_os_str())
}
fn extensions(environment: &BTreeMap<OsString, OsString>) -> Vec<OsString> {
    let value = variable(environment, "PATHEXT")
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let value = if value.is_empty() {
        ".com;.exe;.bat;.cmd"
    } else {
        &value
    };
    value
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|value| {
            OsString::from(if value.starts_with('.') {
                value.to_owned()
            } else {
                format!(".{value}")
            })
        })
        .collect()
}
fn find(path: &Path, directory: &Path, extensions: &[OsString]) -> Option<PathBuf> {
    let exists = |candidate: &Path| {
        let absolute = directory.join(candidate);
        absolute.metadata().is_ok_and(|metadata| !metadata.is_dir())
    };
    if (extensions.is_empty() || path.extension().is_some()) && exists(path) {
        return Some(path.into());
    }
    for extension in extensions {
        let mut name = path.as_os_str().to_owned();
        name.push(extension);
        let candidate = PathBuf::from(name);
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    None
}
fn same_file(left: &Path, right: &Path) -> bool {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        GetFileInformationByHandle,
    };
    let identity = |path: &Path| -> Option<(u32, u32, u32)> {
        let file = File::options()
            .read(true)
            // Go os.fileStat.loadFileId requests metadata without read-data access.
            .access_mode(0)
            .share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .ok()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the file owns a live handle and info is a writable initialized structure.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return None;
        }
        Some((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    };
    identity(left).is_some_and(|value| Some(value) == identity(right))
}
pub(crate) fn lookup(
    environment: &BTreeMap<OsString, OsString>,
    directory: &Path,
) -> Result<PathBuf, Error> {
    let extensions = extensions(environment);
    let permit_relative = variable(environment, "GODEBUG")
        .unwrap_or_default()
        .to_string_lossy()
        .split(',')
        .rev()
        .find(|value| value.starts_with("execerrdot="))
        .is_some_and(|value| value == "execerrdot=0");
    let mut dot = None;
    if variable(environment, "NoDefaultCurrentDirectoryInExePath").is_none()
        && let Some(found) = find(Path::new("crontab"), directory, &extensions)
    {
        if permit_relative {
            return Ok(found);
        }
        dot = Some(found);
    }
    for entry in std::env::split_paths(variable(environment, "PATH").unwrap_or_default()) {
        if entry.as_os_str().is_empty() {
            continue;
        }
        if let Some(found) = find(&entry.join("crontab"), directory, &extensions) {
            if let Some(implicit) = &dot
                && !same_file(&directory.join(implicit), &directory.join(&found))
            {
                break;
            }
            if !found.is_absolute() && !permit_relative {
                if dot.is_none() {
                    dot = Some(found);
                }
                continue;
            }
            return Ok(found);
        }
    }
    Err(format!(
        "exec: \"crontab\": {}",
        if dot.is_some() {
            "cannot run executable found relative to current directory"
        } else {
            "executable file not found in %PATH%"
        }
    )
    .into())
}
