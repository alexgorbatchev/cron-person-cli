//! Execute an already-resolved Unix path without libc's ENOEXEC shell fallback.
use std::{
    collections::BTreeMap,
    ffi::{CString, OsString},
    io,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    process::Command,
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
