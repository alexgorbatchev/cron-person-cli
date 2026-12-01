//! Go 1.26.11 Windows executable lookup and direct process creation.
//! Derived from lp_windows.go and exec_windows.go; see ../NOTICES.md and ../LICENSE-GO.
use crate::native::{Error, SystemCrontab};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{ExitStatus, Output},
    ptr, thread,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
    System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
        EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE,
        InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
        STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
        UpdateProcThreadAttribute, WaitForSingleObject,
    },
};

fn succeeded(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut encoded: Vec<_> = value.encode_wide().collect();
    if encoded.contains(&0) {
        return Err(io::Error::from_raw_os_error(87));
    }
    encoded.push(0);
    Ok(encoded)
}

fn environment_block(environment: &BTreeMap<OsString, OsString>) -> io::Result<Vec<u16>> {
    let mut sorted = BTreeMap::new();
    let mut environment = environment.clone();
    if variable(&environment, "SYSTEMROOT").is_none() {
        environment.insert(
            "SYSTEMROOT".into(),
            std::env::var_os("SYSTEMROOT").unwrap_or_default(),
        );
    }
    for (key, value) in environment {
        let folded: Vec<_> = key.to_ascii_uppercase().encode_wide().collect();
        let mut entry = key;
        entry.push("=");
        entry.push(value);
        sorted.insert(folded, wide(&entry)?);
    }
    let mut block: Vec<_> = sorted.into_values().flatten().collect();
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

// The parent end is never inheritable; only the child end enters HANDLE_LIST.
fn stdio(piped: bool, input: bool) -> io::Result<(Option<File>, File)> {
    let (parent, child) = if piped {
        let (read, write) = io::pipe()?;
        let read = File::from(OwnedHandle::from(read));
        let write = File::from(OwnedHandle::from(write));
        let (parent, child) = if input { (write, read) } else { (read, write) };
        (Some(parent), child)
    } else {
        (None, File::options().read(input).write(!input).open("NUL")?)
    };
    // SAFETY: child owns the live handle; inheritance changes only this owned endpoint.
    succeeded(unsafe {
        SetHandleInformation(
            child.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    })?;
    Ok((parent, child))
}

// u128 storage gives the opaque attribute list 16-byte alignment on both Windows targets.
struct Attributes(Vec<u128>);
impl Attributes {
    fn new(handles: &[HANDLE]) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: a null list queries the required allocation size and writes only bytes.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut bytes) };
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0; bytes.div_ceil(size_of::<u128>())];
        // SAFETY: storage is aligned, writable, and at least bytes long.
        succeeded(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut bytes)
        })?;
        let mut attributes = Self(storage);
        // SAFETY: the initialized list and handle slice remain alive through CreateProcessW.
        succeeded(unsafe {
            UpdateProcThreadAttribute(
                attributes.0.as_mut_ptr().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                ptr::null_mut(),
                ptr::null(),
            )
        })?;
        Ok(attributes)
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: this owner exists only after successful list initialization.
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

struct Process<H: AsRawHandle> {
    handle: H,
    running: bool,
}
impl<H: AsRawHandle> Process<H> {
    fn new(handle: H) -> Self {
        Self {
            handle,
            running: true,
        }
    }
    fn disarm(&mut self) {
        self.running = false;
    }
    fn stop(&mut self) {
        if self.running {
            // SAFETY: this owner holds a live process handle with terminate/synchronize access.
            unsafe {
                TerminateProcess(self.handle.as_raw_handle(), 1);
                WaitForSingleObject(self.handle.as_raw_handle(), INFINITE);
            }
            self.running = false;
        }
    }
    fn wait(&mut self) -> io::Result<ExitStatus> {
        let mut code = 0;
        // SAFETY: the process handle is owned and code is a writable DWORD.
        unsafe {
            if WaitForSingleObject(self.handle.as_raw_handle(), INFINITE) != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            succeeded(GetExitCodeProcess(self.handle.as_raw_handle(), &mut code))?;
        }
        self.running = false;
        Ok(ExitStatus::from_raw(code))
    }
}
impl<H: AsRawHandle> Drop for Process<H> {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn run(
    system: &SystemCrontab,
    content: Option<&[u8]>,
) -> Result<(Output, io::Result<()>), Error> {
    let executable = lookup(&system.environment, &system.directory)?;
    let (mut process, pipes) = spawn(
        &executable,
        &system.environment,
        &system.directory,
        content.is_some(),
    )
    .map_err(|error| Error::spawn(error, &executable))?;
    let result = output(process.handle.as_handle(), pipes, content).map_err(Error::from);
    process.running = false;
    result
}

fn output(
    handle: BorrowedHandle<'_>,
    [stdin, stdout, stderr]: [Option<File>; 3],
    content: Option<&[u8]>,
) -> io::Result<(Output, io::Result<()>)> {
    thread::scope(|scope| {
        // This guard drops before the scope joins threads on error or unwind.
        let mut process = Process::new(handle);
        let mut reader = Process::new(handle);
        let stderr = thread::Builder::new().spawn_scoped(scope, move || {
            let mut bytes = Vec::new();
            if let Some(mut file) = stderr {
                file.read_to_end(&mut bytes)?;
            }
            // Calling a method captures the complete guard in this closure.
            // Capturing only its bool leaves Drop in the parent thread.
            reader.disarm();
            Ok(bytes)
        })?;
        let copied = stdin.map_or(Ok(()), |mut file| {
            file.write_all(content.unwrap_or_default())
        });
        let mut bytes = Vec::new();
        let read = stdout.map_or(Ok(0), |mut file| file.read_to_end(&mut bytes));
        if read.is_err() {
            process.stop();
        }
        // Join the stderr reader before propagating either read result.
        let stderr = stderr
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("crontab output reader panicked")));
        read?;
        Ok((
            Output {
                status: process.wait()?,
                stdout: bytes,
                stderr: stderr?,
            },
            copied,
        ))
    })
}

fn spawn(
    executable: &Path,
    environment: &BTreeMap<OsString, OsString>,
    directory: &Path,
    write: bool,
) -> io::Result<(Process<OwnedHandle>, [Option<File>; 3])> {
    let application = wide(directory.join(executable).as_os_str())?;
    let directory = wide(directory.as_os_str())?;
    let mut command = wide(OsStr::new(if write { "crontab -" } else { "crontab -l" }))?;
    let environment = environment_block(environment)?;
    let (parent_in, child_in) = stdio(write, true)?;
    let (parent_out, child_out) = stdio(!write, false)?;
    let (parent_err, child_err) = stdio(true, false)?;
    let handles = [
        child_in.as_raw_handle(),
        child_out.as_raw_handle(),
        child_err.as_raw_handle(),
    ];
    let mut attributes = Attributes::new(&handles)?;
    let startup = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW {
            cb: size_of::<STARTUPINFOEXW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: handles[0],
            hStdOutput: handles[1],
            hStdError: handles[2],
            ..Default::default()
        },
        lpAttributeList: attributes.0.as_mut_ptr().cast(),
    };
    let mut information = PROCESS_INFORMATION::default();
    // SAFETY: UTF-16 buffers are terminated, command is mutable, and all handles/attributes stay alive.
    succeeded(unsafe {
        CreateProcessW(
            application.as_ptr(),
            command.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            directory.as_ptr(),
            &startup.StartupInfo,
            &mut information,
        )
    })?;
    // SAFETY: successful CreateProcessW transfers two distinct handles to their owners.
    drop(unsafe { OwnedHandle::from_raw_handle(information.hThread) });
    Ok((
        Process::new(
            // SAFETY: this process handle has not been adopted or closed elsewhere.
            unsafe { OwnedHandle::from_raw_handle(information.hProcess) },
        ),
        [parent_in, parent_out, parent_err],
    ))
}

fn variable<'a>(environment: &'a BTreeMap<OsString, OsString>, name: &str) -> Option<&'a OsStr> {
    environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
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
    let direct = (extensions.is_empty() || path.extension().is_some()).then(|| path.to_owned());
    direct
        .into_iter()
        .chain(extensions.iter().map(|extension| {
            let mut name = path.as_os_str().to_owned();
            name.push(extension);
            PathBuf::from(name)
        }))
        .find(|candidate| {
            directory
                .join(candidate)
                .metadata()
                .is_ok_and(|metadata| !metadata.is_dir())
        })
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
    let permit_relative =
        crate::native::permit_relative(variable(environment, "GODEBUG").unwrap_or_default());
    // The empty prefix represents Go's implicit current-directory candidate.
    // Keep it ahead of PATH so the first relative hit retains SameFile precedence.
    let paths = std::iter::once(PathBuf::new())
        .filter(|_| variable(environment, "NoDefaultCurrentDirectoryInExePath").is_none())
        .chain(
            std::env::split_paths(variable(environment, "PATH").unwrap_or_default())
                .filter(|entry| !entry.as_os_str().is_empty()),
        );
    let mut dot = None;
    for entry in paths {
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

#[cfg(test)]
#[path = "../tests/support/windows_internal.rs"]
mod tests;
