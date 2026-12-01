#![cfg(unix)]
#[path = "support/recorded.rs"]
mod recorded;

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "bootstrap-reply-contract-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }

    fn driver(&self, reply: &str) -> Result<PathBuf> {
        let path = self.0.join("driver");
        // Drain the real adapter's stdin before exiting, so EPIPE cannot hide
        // a malformed reply behind an unrelated write failure.
        fs::write(
            &path,
            format!(
                "#!/bin/sh\nwhile IFS= read -r line || [ -n \"$line\" ]; do :; done\nprintf '%s' '{reply}'\n"
            ),
        )?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        Ok(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            if std::thread::panicking() {
                eprintln!("fixture cleanup {}: {error}", self.0.display());
            } else {
                panic!("fixture cleanup {}: {error}", self.0.display());
            }
        }
    }
}

struct Consumer(Option<Child>);

impl Consumer {
    fn wait(mut self) -> Result<Output> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while let Some(child) = self.0.as_mut() {
            if child.try_wait()?.is_some() {
                return Ok(self
                    .0
                    .take()
                    .ok_or("missing consumer")?
                    .wait_with_output()?);
            }
            if Instant::now() >= deadline {
                return Err("adapter contract consumer timed out".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("missing consumer".into())
    }
}

impl Drop for Consumer {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            // Each fixture driver uses shell builtins only and exits after
            // stdin closes. A failed consumer must still be killed and reaped.
            if let Err(error) = child.kill()
                && error.kind() != std::io::ErrorKind::InvalidInput
            {
                eprintln!("consumer kill failed: {error}");
            }
            if let Err(error) = child.wait() {
                eprintln!("consumer reap failed: {error}");
            }
        }
    }
}

#[test]
fn driver_reply_errors_and_values_cross_the_public_boundary() -> Result<()> {
    let fixture = Fixture::new()?;
    for (reply, value, error) in [
        (r#"{"value":"complete","error":""}"#, "complete", ""),
        (
            r#"{"value":"must not escape","error":"fixture refused request"}"#,
            "",
            "fixture refused request",
        ),
        (
            r#"{"value":"#,
            "",
            "EOF while parsing a value at line 1 column 9",
        ),
        (
            r#"{"value":1,"error":""}"#,
            "",
            "invalid type: integer `1`, expected a string at line 1 column 10",
        ),
    ] {
        let driver = fixture.driver(reply)?;
        let child = Command::new(std::env::current_exe()?)
            .args(["--exact", "public_boundary_consumer", "--nocapture"])
            .env("BOOTSTRAP_CONTRACT_CONSUMER", "1")
            .env("BOOTSTRAP_FIXTURE_DRIVER", &driver)
            .env("BOOTSTRAP_RUST_PROBE", "unused-by-reply-fixture")
            .env("BOOTSTRAP_CONTRACT_VALUE", value)
            .env("BOOTSTRAP_CONTRACT_ERROR", error)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let output = Consumer(Some(child)).wait()?;
        assert!(output.status.success(), "reply {reply:?}: {output:?}");
    }
    Ok(())
}

#[test]
fn public_boundary_consumer() -> Result<()> {
    if std::env::var_os("BOOTSTRAP_CONTRACT_CONSUMER").is_none() {
        return Ok(());
    }
    let expected_value = std::env::var("BOOTSTRAP_CONTRACT_VALUE")?;
    let expected_error = std::env::var("BOOTSTRAP_CONTRACT_ERROR")?;
    let actual = recorded::scenario(r#"{"op":"command"}"#.into());
    if expected_error.is_empty() {
        assert_eq!(actual, Ok(expected_value));
    } else {
        assert_eq!(actual, Err(expected_error));
    }
    Ok(())
}
