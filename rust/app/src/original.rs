use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, ExitStatus};

const ROOT: &str = match option_env!("RUST_ANYTHING_REPO") {
    Some(root) => root,
    None => concat!(env!("CARGO_MANIFEST_DIR"), "/../.."),
};
const PROGRAM: &str = if cfg!(windows) {
    "bin/cron-person-go-reference.exe"
} else {
    "bin/cron-person-go-reference"
};
const FALLBACK_LOG: &str = "RUST_ANYTHING_FALLBACK_LOG";

fn log() -> Option<std::fs::File> {
    let path = std::env::var_os(FALLBACK_LOG)?;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()
}

/// Tells `rust-anything app replay` this build counts its fallbacks, even when it makes none.
pub fn report_fallbacks() {
    let _ = log();
}

/// Runs the original with the same arguments, stdin and environment, and passes its output and
/// exit code through. Each call is one fallback.
pub fn run(args: &[OsString]) -> ExitCode {
    if let Some(mut file) = log() {
        let line: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let _ = writeln!(file, "{}", line.join(" "));
    }
    let program = std::env::var_os("CRON_PERSON_GO_REFERENCE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(ROOT).join(PROGRAM));
    let mut command = Command::new(&program);
    command.args(args);
    let status = command.status();
    match status {
        Ok(status) => {
            #[cfg(windows)]
            if let Some(code) = status.code()
                && code as u32 > u8::MAX as u32
            {
                std::process::exit(code);
            }
            ExitCode::from(exit_code(status))
        }
        Err(e) => {
            eprintln!(
                "front door: cannot run the original `{}`: {e}",
                program.display()
            );
            ExitCode::from(127)
        }
    }
}

fn exit_code(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return (code & 0xff) as u8;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return (128 + signal) as u8;
        }
    }
    1
}
