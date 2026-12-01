#[path = "../tests/support/fixture.rs"]
mod fixture;

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
};

fn main() -> ExitCode {
    if let Err(error) = signals::install() {
        eprintln!("recorded CLI signal handling: {error}");
        return ExitCode::FAILURE;
    }
    let mut args = std::env::args_os().skip(1);
    let Some(executable) = args.next() else {
        eprintln!("expected executable followed by CLI arguments");
        return ExitCode::FAILURE;
    };
    let aliases = match aliases() {
        Ok(aliases) => aliases,
        Err(error) => {
            eprintln!("recorded CLI aliases: {error}");
            return ExitCode::FAILURE;
        }
    };
    let capture_directory =
        std::env::var_os("CRON_PERSON_REPLAY_CAPTURE_DIRECTORY").map(PathBuf::from);
    match fixture::run_with_capture(
        Path::new(&executable),
        &args.collect::<Vec<_>>(),
        &aliases,
        signals::pending(),
        capture_directory.as_deref(),
    ) {
        Ok(output) => {
            if let Err(error) = emit(&output.stdout, &output.stderr) {
                eprintln!("writing recorded CLI output: {error}");
                return ExitCode::FAILURE;
            }
            if let Some(code) = signals::interrupted() {
                return code;
            }
            if let Some(directory) = &capture_directory
                && let Err(error) = completion(directory, output.status.code())
            {
                eprintln!("recorded CLI completion receipt: {error}");
                return ExitCode::FAILURE;
            }
            if let Some(code) = output.status.code() {
                return ExitCode::from(code as u8);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt as _;
                if let Some(signal) = output.status.signal() {
                    // SAFETY: restore this signal's default disposition, then deliver
                    // the target's terminating signal to this process only.
                    unsafe {
                        libc::signal(signal, libc::SIG_DFL);
                        libc::raise(signal);
                    }
                }
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            let result = emit(&error.stdout, &error.stderr);
            if let Err(write_error) = result {
                eprintln!("writing partial recorded CLI output: {write_error}");
            }
            eprintln!("recorded CLI fixture: {error}");
            signals::interrupted().unwrap_or(ExitCode::FAILURE)
        }
    }
}

#[cfg(unix)]
fn completion(directory: &Path, code: Option<i32>) -> std::io::Result<()> {
    use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt as _};
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join("driver-result.json"))?;
    write!(
        file,
        "{{\"schema\":\"rust-anything/fixture-result@1\",\"code\":{}}}",
        code.map_or_else(|| "null".into(), |code| code.to_string())
    )
}

#[cfg(not(unix))]
fn completion(directory: &Path, code: Option<i32>) -> std::io::Result<()> {
    let _ = (directory, code);
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "recorded CLI completion requires POSIX capture",
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt as _};

    #[test]
    fn completion_keeps_actual_nonzero_code_and_refuses_overwrite() {
        let root = tempfile::tempdir().unwrap();
        completion(root.path(), Some(7)).unwrap();
        let path = root.path().join("driver-result.json");
        let before = fs::read(&path).unwrap();
        let actual: serde_json::Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(
            actual,
            serde_json::json!({"schema":"rust-anything/fixture-result@1","code":7})
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            completion(root.path(), Some(0)).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn completion_records_signal_status_as_null() {
        let root = tempfile::tempdir().unwrap();
        completion(root.path(), None).unwrap();
        let actual: serde_json::Value =
            serde_json::from_slice(&fs::read(root.path().join("driver-result.json")).unwrap())
                .unwrap();
        assert_eq!(
            actual,
            serde_json::json!({"schema":"rust-anything/fixture-result@1","code":null})
        );
    }
}

#[cfg(unix)]
mod signals {
    use std::{
        io,
        process::ExitCode,
        sync::atomic::{AtomicI32, Ordering},
    };

    static INTERRUPTED: AtomicI32 = AtomicI32::new(0);

    extern "C" fn record(signal: libc::c_int) {
        let _ = INTERRUPTED.compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst);
    }

    pub fn install() -> io::Result<()> {
        for signal in [libc::SIGTERM, libc::SIGINT] {
            // SAFETY: the process-lifetime C handler performs only a lock-free
            // AtomicI32 operation and returns, so target pipes can drain. The
            // outer supervisor owns the finite grace and final group SIGKILL.
            if unsafe { libc::signal(signal, record as *const () as libc::sighandler_t) }
                == libc::SIG_ERR
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    pub fn interrupted() -> Option<ExitCode> {
        let signal = INTERRUPTED.load(Ordering::SeqCst);
        (signal != 0).then(|| ExitCode::from((128 + signal) as u8))
    }

    pub fn pending() -> &'static AtomicI32 {
        &INTERRUPTED
    }
}

#[cfg(not(unix))]
mod signals {
    static PENDING: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    pub fn install() -> std::io::Result<()> {
        Ok(())
    }
    pub fn interrupted() -> Option<std::process::ExitCode> {
        None
    }
    pub fn pending() -> &'static std::sync::atomic::AtomicI32 {
        &PENDING
    }
}

fn aliases() -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let value = std::env::var("CRON_PERSON_REPLAY_EXECUTABLE_ALIASES")?;
    let aliases: Vec<PathBuf> = serde_json::from_str(&value)?;
    if aliases.iter().any(|path| !path.is_absolute()) {
        return Err("every recorded executable alias must be absolute".into());
    }
    Ok(aliases)
}

fn emit(stdout: &[u8], stderr: &[u8]) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    // Attempt both streams even if one consumer has failed.
    let out_result = out.write_all(stdout).and_then(|()| out.flush());
    let err_result = err.write_all(stderr).and_then(|()| err.flush());
    out_result.and(err_result)
}
