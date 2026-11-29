//! Recorder isolation, console interrupts, and typed child results.

use std::{io, process::ExitStatus};
use tokio::process::Command;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Interrupt,
    Terminate,
}

#[cfg(unix)]
pub struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    pub fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }
    pub async fn next(&mut self) -> Signal {
        tokio::select! {
            _ = self.interrupt.recv() => Signal::Interrupt,
            _ = self.terminate.recv() => Signal::Terminate,
            _ = self.hangup.recv() => Signal::Terminate,
        }
    }
}

#[cfg(windows)]
pub struct Signals {
    interrupt: tokio::signal::windows::CtrlC,
    break_: tokio::signal::windows::CtrlBreak,
    close: tokio::signal::windows::CtrlClose,
    logoff: tokio::signal::windows::CtrlLogoff,
    shutdown: tokio::signal::windows::CtrlShutdown,
}

#[cfg(windows)]
impl Signals {
    pub fn new() -> io::Result<Self> {
        use tokio::signal::windows;
        Ok(Self {
            interrupt: windows::ctrl_c()?,
            break_: windows::ctrl_break()?,
            close: windows::ctrl_close()?,
            logoff: windows::ctrl_logoff()?,
            shutdown: windows::ctrl_shutdown()?,
        })
    }
    pub async fn next(&mut self) -> Signal {
        tokio::select! {
            _ = self.interrupt.recv() => Signal::Interrupt,
            _ = self.break_.recv() => Signal::Interrupt,
            _ = self.close.recv() => Signal::Terminate,
            _ = self.logoff.recv() => Signal::Terminate,
            _ = self.shutdown.recv() => Signal::Terminate,
        }
    }
}

pub fn recorder_attributes(command: &mut Command) {
    #[cfg(unix)]
    // SAFETY: the pre-exec callback invokes only async-signal-safe setsid and
    // reads errno. A new session prevents terminal signals reaching exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP);
}

pub fn interrupt_recorder(pid: u32) -> Result<(), Vec<u8>> {
    #[cfg(unix)]
    {
        // SAFETY: kill targets only this invocation's recorder, never its
        // process group. Exec owns cancellation and history finalization.
        if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        Err(filelock_rs::filelock::Error::Os(error).error_bytes())
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
        // SAFETY: the recorder was created with this process-group ID. Go's
        // os/signal maps CTRL_BREAK_EVENT to os.Interrupt in the recorder.
        if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) } != 0 {
            return Ok(());
        }
        Err([
            b"GenerateConsoleCtrlEvent: ".as_slice(),
            &filelock_rs::filelock::Error::Os(io::Error::last_os_error()).error_bytes(),
        ]
        .concat())
    }
}

pub fn recorder_result(result: io::Result<ExitStatus>) -> Result<u32, (Vec<u8>, u32)> {
    match result {
        Ok(status) => {
            if let Some(code) = status.code() {
                return Ok(code as u32);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                let signal = status.signal().unwrap_or_default();
                let core = if status.core_dumped() {
                    " (core dumped)"
                } else {
                    ""
                };
                Err((
                    format!(
                        "task recorder failed: signal: {}{core}",
                        signal_name(signal)
                    )
                    .into_bytes(),
                    128 + signal as u32,
                ))
            }
            #[cfg(windows)]
            {
                let _ = status;
                Err((
                    b"task recorder failed: process exited without a status".to_vec(),
                    1,
                ))
            }
        }
        Err(error) => Err((
            [
                b"task recorder failed: ".as_slice(),
                &filelock_rs::filelock::Error::Os(error).error_bytes(),
            ]
            .concat(),
            1,
        )),
    }
}

#[cfg(unix)]
fn signal_name(signal: i32) -> String {
    // Go syscall's signal names, independent of libc locale and strsignal's
    // shared buffer. This table follows the actual target's syscall contract.
    #[cfg(target_os = "macos")]
    let names = [
        "",
        "hangup",
        "interrupt",
        "quit",
        "illegal instruction",
        "trace/BPT trap",
        "abort trap",
        "EMT trap",
        "floating point exception",
        "killed",
        "bus error",
        "segmentation fault",
        "bad system call",
        "broken pipe",
        "alarm clock",
        "terminated",
        "urgent I/O condition",
        "suspended (signal)",
        "suspended",
        "continued",
        "child exited",
        "stopped (tty input)",
        "stopped (tty output)",
        "I/O possible",
        "cputime limit exceeded",
        "filesize limit exceeded",
        "virtual timer expired",
        "profiling timer expired",
        "window size changes",
        "information request",
        "user defined signal 1",
        "user defined signal 2",
    ];
    #[cfg(not(target_os = "macos"))]
    let names = [
        "",
        "hangup",
        "interrupt",
        "quit",
        "illegal instruction",
        "trace/breakpoint trap",
        "aborted",
        "bus error",
        "floating point exception",
        "killed",
        "user defined signal 1",
        "segmentation fault",
        "user defined signal 2",
        "broken pipe",
        "alarm clock",
        "terminated",
        "stack fault",
        "child exited",
        "continued",
        "stopped (signal)",
        "stopped",
        "stopped (tty input)",
        "stopped (tty output)",
        "urgent I/O condition",
        "CPU time limit exceeded",
        "file size limit exceeded",
        "virtual timer expired",
        "profiling timer expired",
        "window changed",
        "I/O possible",
        "power failure",
        "bad system call",
    ];
    names
        .get(signal as usize)
        .filter(|name| !name.is_empty())
        .map_or_else(|| format!("signal {signal}"), |name| (*name).to_owned())
}
