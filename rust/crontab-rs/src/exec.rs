//! Execute an already-resolved Unix path without libc's ENOEXEC shell fallback.
use crate::native::{Error, SystemCrontab};
use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr, OsString},
    fs,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
};

pub(crate) fn exact_program(
    command: &mut Command,
    environment: &BTreeMap<OsString, OsString>,
) -> io::Result<()> {
    let program = CString::new(command.get_program().as_bytes())?;
    let args = std::iter::once(std::ffi::OsStr::new("crontab"))
        .chain(command.get_args())
        .map(|arg| CString::new(arg.as_bytes()))
        .collect::<Result<Vec<_>, _>>()?;
    let environment = environment
        .iter()
        .map(|(key, value)| CString::new([key.as_bytes(), b"=", value.as_bytes()].concat()))
        .collect::<Result<Vec<_>, _>>()?;
    let pointers = |strings: &[CString]| {
        strings
            .iter()
            .map(|s| s.as_ptr() as usize)
            .chain([0])
            .collect::<Vec<_>>()
    };
    let argv = pointers(&args);
    let envp = pointers(&environment);
    // SAFETY: storage and pointer arrays are allocated before fork and owned by
    // the closure. Exposed addresses round-trip through usize (Send + Sync).
    // Only async-signal-safe execve and errno access run after fork, following
    // Command's stdio/cwd/signal setup. There is no allocation or environment lock.
    unsafe {
        command.pre_exec(move || {
            let _keep_alive = (&args, &environment);
            libc::execve(program.as_ptr(), argv.as_ptr().cast(), envp.as_ptr().cast());
            Err(io::Error::last_os_error())
        });
    }
    Ok(())
}

fn lookup(system: &SystemCrontab) -> Result<PathBuf, Error> {
    let path = system
        .environment
        .get(OsStr::new("PATH"))
        .map_or(OsStr::new(""), OsString::as_os_str);
    if !path.is_empty() {
        for dir in std::env::split_paths(path) {
            let file = dir.join("crontab");
            let absolute = system.directory.join(&file);
            if fs::metadata(&absolute).is_ok_and(|m| !m.is_dir())
                && rustix::fs::accessat(
                    rustix::fs::CWD,
                    &absolute,
                    rustix::fs::Access::EXEC_OK,
                    rustix::fs::AtFlags::EACCESS,
                )
                .is_ok()
            {
                let godebug = system
                    .environment
                    .get(OsStr::new("GODEBUG"))
                    .map_or(OsStr::new(""), OsString::as_os_str);
                if !file.is_absolute() && !crate::native::permit_relative(godebug) {
                    return Err("exec: \"crontab\": cannot run executable found relative to current directory".to_owned().into());
                }
                return Ok(file);
            }
        }
    }
    Err("exec: \"crontab\": executable file not found in $PATH"
        .to_owned()
        .into())
}

pub(crate) fn run(
    system: &SystemCrontab,
    content: Option<&[u8]>,
) -> Result<(Output, io::Result<()>), Error> {
    let executable = lookup(system)?;
    let stdio = |capture| {
        if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        }
    };
    let mut cmd = Command::new(&executable);
    cmd.arg0("crontab")
        .arg(if content.is_some() { "-" } else { "-l" })
        .env_clear()
        .envs(&system.environment)
        .current_dir(&system.directory)
        .stdin(stdio(content.is_some()))
        .stdout(stdio(content.is_none()))
        .stderr(Stdio::piped());
    let child = exact_program(&mut cmd, &system.environment)
        .and_then(|()| cmd.spawn())
        .map_err(|error| Error::spawn(error, &executable))?;
    thread::scope(|scope| {
        let mut child = child;
        let writer = child.stdin.take().map(|mut stdin| {
            scope.spawn(move || {
                // cgo hosts may terminate on SIGPIPE. Block it only in this short-lived
                // writer thread; pending pipe signals disappear when the thread exits.
                let mut signals = nix::sys::signal::SigSet::empty();
                signals.add(nix::sys::signal::Signal::SIGPIPE);
                signals.thread_block().map_err(io::Error::from)?;
                stdin.write_all(content.unwrap_or_default())
            })
        });
        let output = child.wait_with_output();
        let copied = writer.and_then(|w| w.join().ok()).unwrap_or(Ok(()));
        output.map(|output| (output, copied))
    })
    .map_err(Error::from)
}
