//! Byte-preserving crontab text and native system-process operations.
#![forbid(unsafe_code)]

#[cfg(unix)]
use crate::exec as platform;
#[cfg(windows)]
use crate::windows as platform;
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::ExitStatus,
};
use std::{error, fmt, io};

pub const BLOCK_START: &[u8] = b"# >>> cron-person managed block (DO NOT EDIT DIRECTLY) >>>";
pub const BLOCK_END: &[u8] = b"# <<< cron-person managed block <<<";

/// Diagnostics can contain arbitrary stderr/path bytes. Display is a UTF-8 view.
#[derive(Debug)]
pub struct Error {
    pub bytes: Vec<u8>,
    pub source: Option<io::Error>,
    pub status: Option<std::process::ExitStatus>,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.bytes))
    }
}
impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        self.source.as_ref().map(|e| e as _)
    }
}
impl From<String> for Error {
    fn from(text: String) -> Self {
        Self {
            bytes: text.into_bytes(),
            source: None,
            status: None,
        }
    }
}

impl Error {
    pub(crate) fn spawn(error: io::Error, executable: &std::path::Path) -> Self {
        let mut error = Self::from(error);
        let prefix = [
            b"fork/exec ",
            executable.as_os_str().as_encoded_bytes(),
            b": ",
        ]
        .concat();
        error.bytes.splice(..0, prefix);
        error
    }
}

fn malformed(description: &str, marker: &[u8], matching: &str) -> Error {
    format!(
        "malformed crontab: {description} {:?} without matching {matching} marker",
        String::from_utf8_lossy(marker)
    )
    .into()
}

/// Match whole marker lines, allowing a single CR before LF or EOF.
pub fn remove_block(existing: &[u8]) -> Result<Vec<u8>, Error> {
    let (mut start, mut end) = (None, None);
    let mut offset = 0;
    for line in existing.split_inclusive(|&b| b == b'\n') {
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if content == BLOCK_START {
            if start.is_some() && end.is_none() {
                return Err(malformed("nested", BLOCK_START, "end"));
            }
            if end.is_some() {
                return Err(
                    "ambiguous crontab: multiple cron-person managed blocks found"
                        .to_owned()
                        .into(),
                );
            }
            start = Some(offset);
        } else if content == BLOCK_END {
            if start.is_none() || end.is_some() {
                return Err(malformed("unexpected", BLOCK_END, "start"));
            }
            end = Some(offset + line.len());
        }
        offset += line.len();
    }
    match (start, end) {
        (Some(_), None) => Err(malformed("unclosed", BLOCK_START, "end")),
        (Some(start), Some(end)) => Ok([&existing[..start], &existing[end..]].concat()),
        _ => Ok(existing.to_vec()),
    }
}

/// Remove the old block, trim only trailing LF bytes, then append without validating the new block.
pub fn merge_crontab(existing: &[u8], managed: &[u8]) -> Result<Vec<u8>, Error> {
    let mut cleaned = remove_block(existing)?;
    cleaned.truncate(
        cleaned
            .iter()
            .rposition(|&b| b != b'\n')
            .map_or(0, |i| i + 1),
    );
    if !managed.is_empty() {
        if !cleaned.is_empty() {
            cleaned.extend_from_slice(b"\n\n");
        }
        cleaned.extend_from_slice(managed);
    }
    if !cleaned.is_empty() {
        cleaned.push(b'\n');
    }
    Ok(cleaned)
}

/// A per-invocation environment and directory, never process-global mutations.
pub struct SystemCrontab {
    pub environment: BTreeMap<OsString, OsString>,
    pub directory: PathBuf,
}

pub(crate) fn permit_relative(value: &OsStr) -> bool {
    value
        .as_encoded_bytes()
        .split(|&byte| byte == b',')
        .rev()
        .find(|value| value.starts_with(b"execerrdot="))
        .is_some_and(|value| value == b"execerrdot=0")
}

impl SystemCrontab {
    pub fn inherited() -> io::Result<Self> {
        Ok(Self {
            environment: std::env::vars_os().collect(),
            directory: std::env::current_dir()?,
        })
    }
    /// `crontab -l`: return raw stdout; suppress a failed read containing the exact no-crontab substring.
    pub fn read(&self) -> Result<Vec<u8>, Error> {
        self.run(None)
    }
    /// `crontab -`: send exact content; discard stdout; preserve failure diagnostics.
    pub fn write(&self, content: &[u8]) -> Result<(), Error> {
        self.run(Some(content)).map(|_| ())
    }
    fn run(&self, content: Option<&[u8]>) -> Result<Vec<u8>, Error> {
        let context: &[u8] = if content.is_some() {
            b"installing crontab: "
        } else {
            b"reading system crontab (crontab -l): "
        };
        let result = (|| {
            let (output, copied) = platform::run(self, content)?;
            if !output.status.success() {
                if content.is_none()
                    && output
                        .stderr
                        .windows(b"no crontab for".len())
                        .any(|s| s == b"no crontab for")
                {
                    return Ok(Vec::new());
                }
                let mut bytes = status_text(output.status).into_bytes();
                bytes.extend_from_slice(b": ");
                bytes.extend(output.stderr);
                return Err(Error {
                    bytes,
                    source: None,
                    status: Some(output.status),
                });
            }
            if let Err(e) = copied
                && e.kind() != io::ErrorKind::BrokenPipe
            {
                return Err(e.into());
            }
            Ok(output.stdout)
        })();
        result.map_err(|mut error: Error| {
            // Lookup/spawn failures still include the empty stderr suffix from Go's wrapper.
            if error.bytes.starts_with(b"exec:") || error.bytes.starts_with(b"fork/exec") {
                error.bytes.extend_from_slice(b": ");
            }
            error.bytes.splice(..0, context.iter().copied());
            error
        })
    }
}
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        // Preserve the actual errno; ErrorKind alone loses the platform diagnostic.
        let bytes = match error.raw_os_error() {
            Some(code) => {
                filelock_rs::filelock::Error::Os(io::Error::from_raw_os_error(code)).error_bytes()
            }
            None => error.to_string().into_bytes(),
        };
        Self {
            bytes,
            source: Some(error),
            status: None,
        }
    }
}
#[cfg(windows)]
fn status_text(status: ExitStatus) -> String {
    // Go os.ProcessState.String renders large Windows DWORD codes in hex.
    let code = status.code().unwrap_or_default() as u32;
    if code >= 1 << 16 {
        format!("exit status 0x{code:x}")
    } else {
        format!("exit status {code}")
    }
}
#[cfg(unix)]
fn status_text(status: ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    let signal = status.signal().unwrap_or_default();
    let fallback = format!("signal {signal}");
    // Native constants carry the platform numbering; only Go's wording differs.
    let name = match (signal, cfg!(target_os = "linux")) {
        (0, _) => "",
        (libc::SIGHUP, _) => "hangup",
        (libc::SIGINT, _) => "interrupt",
        (libc::SIGQUIT, _) => "quit",
        (libc::SIGILL, _) => "illegal instruction",
        (libc::SIGTRAP, true) => "trace/breakpoint trap",
        (libc::SIGTRAP, false) => "trace/BPT trap",
        (libc::SIGABRT, true) => "aborted",
        (libc::SIGABRT, false) => "abort trap",
        (libc::SIGBUS, _) => "bus error",
        (libc::SIGFPE, _) => "floating point exception",
        (libc::SIGKILL, _) => "killed",
        (libc::SIGUSR1, _) => "user defined signal 1",
        (libc::SIGSEGV, _) => "segmentation fault",
        (libc::SIGUSR2, _) => "user defined signal 2",
        (libc::SIGPIPE, _) => "broken pipe",
        (libc::SIGALRM, _) => "alarm clock",
        (libc::SIGTERM, _) => "terminated",
        #[cfg(target_os = "linux")]
        (libc::SIGSTKFLT, _) => "stack fault",
        #[cfg(target_os = "linux")]
        (libc::SIGPWR, _) => "power failure",
        #[cfg(not(target_os = "linux"))]
        (libc::SIGEMT, _) => "EMT trap",
        #[cfg(not(target_os = "linux"))]
        (libc::SIGINFO, _) => "information request",
        (libc::SIGCHLD, _) => "child exited",
        (libc::SIGCONT, _) => "continued",
        (libc::SIGSTOP, true) => "stopped (signal)",
        (libc::SIGSTOP, false) => "suspended (signal)",
        (libc::SIGTSTP, true) => "stopped",
        (libc::SIGTSTP, false) => "suspended",
        (libc::SIGTTIN, _) => "stopped (tty input)",
        (libc::SIGTTOU, _) => "stopped (tty output)",
        (libc::SIGURG, _) => "urgent I/O condition",
        (libc::SIGXCPU, true) => "CPU time limit exceeded",
        (libc::SIGXCPU, false) => "cputime limit exceeded",
        (libc::SIGXFSZ, true) => "file size limit exceeded",
        (libc::SIGXFSZ, false) => "filesize limit exceeded",
        (libc::SIGVTALRM, _) => "virtual timer expired",
        (libc::SIGPROF, _) => "profiling timer expired",
        (libc::SIGWINCH, true) => "window changed",
        (libc::SIGWINCH, false) => "window size changes",
        (libc::SIGIO, _) => "I/O possible",
        (libc::SIGSYS, _) => "bad system call",
        _ => &fallback,
    };
    format!(
        "signal: {name}{}",
        if status.core_dumped() {
            " (core dumped)"
        } else {
            ""
        }
    )
}

#[cfg(all(test, windows))]
#[test]
fn windows_exit_status_retains_the_unsigned_exception_code() {
    use std::os::windows::process::ExitStatusExt;
    assert_eq!(status_text(ExitStatus::from_raw(7)), "exit status 7");
    assert_eq!(
        status_text(ExitStatus::from_raw(0xc000_013a)),
        "exit status 0xc000013a"
    );
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn wait_status_diagnostics_preserve_go_signal_names_and_core_flags() {
        // Go's syscall signal table and os.ProcessState.String define these
        // diagnostics, including platform-specific names and unknown signals.
        let common = [
            (libc::SIGHUP, "hangup"),
            (libc::SIGINT, "interrupt"),
            (libc::SIGQUIT, "quit"),
            (libc::SIGILL, "illegal instruction"),
            (libc::SIGBUS, "bus error"),
            (libc::SIGFPE, "floating point exception"),
            (libc::SIGKILL, "killed"),
            (libc::SIGUSR1, "user defined signal 1"),
            (libc::SIGSEGV, "segmentation fault"),
            (libc::SIGUSR2, "user defined signal 2"),
            (libc::SIGPIPE, "broken pipe"),
            (libc::SIGALRM, "alarm clock"),
            (libc::SIGTERM, "terminated"),
            (libc::SIGCHLD, "child exited"),
            (libc::SIGCONT, "continued"),
            (libc::SIGTTIN, "stopped (tty input)"),
            (libc::SIGTTOU, "stopped (tty output)"),
            (libc::SIGURG, "urgent I/O condition"),
            (libc::SIGVTALRM, "virtual timer expired"),
            (libc::SIGPROF, "profiling timer expired"),
            (libc::SIGIO, "I/O possible"),
            (libc::SIGSYS, "bad system call"),
            (65, "signal 65"),
        ];
        #[cfg(target_os = "linux")]
        let platform = [
            (libc::SIGTRAP, "trace/breakpoint trap"),
            (libc::SIGABRT, "aborted"),
            (libc::SIGSTKFLT, "stack fault"),
            (libc::SIGPWR, "power failure"),
            (libc::SIGSTOP, "stopped (signal)"),
            (libc::SIGTSTP, "stopped"),
            (libc::SIGXCPU, "CPU time limit exceeded"),
            (libc::SIGXFSZ, "file size limit exceeded"),
            (libc::SIGWINCH, "window changed"),
        ];
        #[cfg(not(target_os = "linux"))]
        let platform = [
            (libc::SIGTRAP, "trace/BPT trap"),
            (libc::SIGABRT, "abort trap"),
            (libc::SIGEMT, "EMT trap"),
            (libc::SIGINFO, "information request"),
            (libc::SIGSTOP, "suspended (signal)"),
            (libc::SIGTSTP, "suspended"),
            (libc::SIGXCPU, "cputime limit exceeded"),
            (libc::SIGXFSZ, "filesize limit exceeded"),
            (libc::SIGWINCH, "window size changes"),
        ];
        for (signal, name) in common.into_iter().chain(platform) {
            for (core, suffix) in [(0, ""), (0x80, " (core dumped)")] {
                assert_eq!(
                    status_text(ExitStatus::from_raw(signal | core)),
                    format!("signal: {name}{suffix}"),
                    "wait status signal={signal}, core={core}"
                );
            }
        }
        assert_eq!(status_text(ExitStatus::from_raw(23 << 8)), "exit status 23");
    }

    #[test]
    fn non_errno_io_error_keeps_its_message_and_source() {
        let error = Error::from(io::Error::other("reader rejected the output"));
        assert_eq!(error.bytes, b"reader rejected the output");
        assert_eq!(
            error.source.as_ref().map(io::Error::kind),
            Some(io::ErrorKind::Other)
        );
        assert!(error.status.is_none());
    }
}
