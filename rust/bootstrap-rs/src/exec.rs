//! Execute an already-resolved Unix path without libc's ENOEXEC shell fallback.
use std::{
    ffi::CString,
    io,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    process::Command,
};

pub(crate) fn exact_program(command: &mut Command, arg0: &std::ffi::OsStr) -> io::Result<()> {
    let program = CString::new(command.get_program().as_bytes())?;
    let args = std::iter::once(arg0)
        .chain(command.get_args())
        .map(|arg| CString::new(arg.as_bytes()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut environment: Vec<_> = std::env::vars_os().collect();
    for (key, value) in command.get_envs() {
        environment.retain(|(existing, _)| existing != key);
        if let Some(value) = value {
            environment.push((key.to_owned(), value.to_owned()));
        }
    }
    let environment = environment
        .into_iter()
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
    // SAFETY: all storage and pointer arrays are allocated before fork and owned by
    // this closure. Exposed pointer addresses round-trip through usize so the
    // closure is Send + Sync. In the child, only async-signal-safe execve and errno
    // access run; no allocation, environment access, locks or unwinding occur.
    // Command has already installed stdio, cwd and signal defaults at this point.
    unsafe {
        command.pre_exec(move || {
            let _keep_alive = (&args, &environment);
            libc::execve(program.as_ptr(), argv.as_ptr().cast(), envp.as_ptr().cast());
            Err(io::Error::last_os_error())
        });
    }
    Ok(())
}
