//! Go os/exec's Windows lookup and native diagnostic contracts.
//! Derived from Go 1.26.11; see ../NOTICES.md and ../LICENSE-GO.
use crate::{bootstrap::Error, quote::quote};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io,
    path::{Path, PathBuf},
};

fn failure(name: &OsStr, message: &str) -> Error {
    Error(
        format!(
            "exec: {}: {message}",
            quote(name.to_string_lossy().as_bytes())
        )
        .into_bytes(),
    )
}
fn extensions() -> Vec<OsString> {
    let value = env::var("PATHEXT").unwrap_or_default().to_lowercase();
    let value = if value.is_empty() {
        ".com;.exe;.bat;.cmd"
    } else {
        &value
    };
    value
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| {
            OsString::from(if s.starts_with('.') {
                s.to_owned()
            } else {
                format!(".{s}")
            })
        })
        .collect()
}
fn has_extension(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().contains('.'))
}
fn find(path: &Path, exts: &[OsString]) -> Option<PathBuf> {
    if (exts.is_empty() || has_extension(path)) && path.is_file() {
        return Some(path.into());
    }
    for ext in exts {
        let mut name = path.as_os_str().to_owned();
        name.push(ext);
        let candidate = PathBuf::from(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
fn permit_relative() -> bool {
    env::var("GODEBUG")
        .unwrap_or_default()
        .split(',')
        .rev()
        .find(|v| v.starts_with("execerrdot="))
        .is_some_and(|v| v == "execerrdot=0")
}
fn same_file(left: &Path, right: &Path) -> bool {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };
    let identity = |path: &Path| -> Option<(u32, u32, u32)> {
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .ok()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: live handle and writable initialized structure for this call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return None;
        }
        Some((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    };
    identity(left).is_some_and(|id| Some(id) == identity(right))
}
fn search(name: &OsStr, exts: &[OsString]) -> Result<PathBuf, Error> {
    let text = name.to_string_lossy();
    if text.contains([':', '\\', '/']) {
        return find(Path::new(name), exts).ok_or_else(|| {
            failure(
                name,
                if has_extension(Path::new(name)) {
                    "file does not exist"
                } else {
                    "executable file not found in %PATH%"
                },
            )
        });
    }
    let mut dot = None;
    if env::var_os("NoDefaultCurrentDirectoryInExePath").is_none()
        && let Some(found) = find(Path::new(name), exts)
    {
        if permit_relative() {
            return Ok(found);
        }
        dot = Some(found);
    }
    for directory in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        if let Some(found) = find(&directory.join(name), exts) {
            if let Some(implicit) = &dot
                && !same_file(implicit, &found)
            {
                break;
            }
            if !found.is_absolute() && !permit_relative() {
                if dot.is_none() {
                    dot = Some(found);
                }
                continue;
            }
            return Ok(found);
        }
    }
    Err(failure(
        name,
        if dot.is_some() {
            "cannot run executable found relative to current directory"
        } else {
            "executable file not found in %PATH%"
        },
    ))
}
pub(crate) fn lookup(name: &OsStr, directory: &Path) -> Result<PathBuf, Error> {
    if name.is_empty() {
        return Err(Error(b"exec: no command".to_vec()));
    }
    if name.as_encoded_bytes().contains(&0) {
        return Err(failure(name, "invalid argument"));
    }
    let exts = extensions();
    let path = Path::new(name);
    let resolved = if path.file_name() == Some(name) {
        search(name, &exts)?
    } else {
        path.into()
    };
    let resolved = if resolved.file_name() == Some(resolved.as_os_str()) {
        Path::new(".").join(resolved)
    } else {
        resolved
    };
    if let Some(ext) = resolved.extension() {
        let ext = format!(".{}", ext.to_string_lossy());
        if exts
            .iter()
            .any(|e| e.to_string_lossy().eq_ignore_ascii_case(&ext))
        {
            return Ok(resolved);
        }
    }
    let check = if directory.as_os_str().is_empty()
        || resolved.has_root()
        || resolved
            .components()
            .any(|c| matches!(c, std::path::Component::Prefix(_)))
    {
        resolved.clone()
    } else {
        directory.join(&resolved)
    };
    let found = search(check.as_os_str(), &exts)?;
    let suffix =
        found.as_os_str().to_string_lossy()[check.as_os_str().to_string_lossy().len()..].to_owned();
    let mut result = resolved.into_os_string();
    result.push(suffix);
    Ok(result.into())
}
pub(crate) fn os_message(error: io::Error) -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FORMAT_MESSAGE_ARGUMENT_ARRAY, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
        FormatMessageW,
    };
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let mut buffer = [0u16; 300];
    for language in [0x409, 0] {
        // SAFETY: writable buffer; IGNORE_INSERTS permits null arguments and source.
        let count = unsafe {
            FormatMessageW(
                FORMAT_MESSAGE_FROM_SYSTEM
                    | FORMAT_MESSAGE_ARGUMENT_ARRAY
                    | FORMAT_MESSAGE_IGNORE_INSERTS,
                std::ptr::null(),
                code as u32,
                language,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                std::ptr::null(),
            )
        };
        if count != 0 {
            return String::from_utf16_lossy(&buffer[..count as usize])
                .trim_end_matches(['\r', '\n'])
                .to_owned();
        }
    }
    format!("winapi error #{code}")
}
