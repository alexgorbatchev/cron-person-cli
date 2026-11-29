//! Test-only data bridge. Each scenario runs in an isolated native Rust process.
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub fn scenario(input: String) -> Result<String, String> {
    let mut child = Command::new(env!("CRON_PERSON_STORE_PROBE"))
        .arg("scenario")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take()
        && let Err(error) = stdin.write_all(input.as_bytes())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.to_string());
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
