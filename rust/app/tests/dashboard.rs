//! Process-level dashboard dispatch, diagnostics, embedded assets and shutdown.

#[path = "support/native.rs"]
mod native_support;

use std::{
    fs, io,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture {
    root: tempfile::TempDir,
    store: PathBuf,
    fallback: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let root = tempfile::tempdir()?;
        Ok(Self {
            store: root.path().join("allowed.json"),
            fallback: root.path().join("fallback.log"),
            root,
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cron-person"));
        command
            .current_dir(self.root.path())
            .arg("--store")
            .arg(&self.store)
            .arg("dashboard")
            .env("AGENT", "1")
            .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
            .env_remove("RUST_ANYTHING_UNIT_DASHBOARD");
        native_support::forbid_fallback(&mut command, &self.fallback);
        command
    }

    fn native(&self, output: &Output) -> io::Result<()> {
        assert!(
            native_support::receipt_is_empty(&self.fallback)?,
            "unexpected Go fallback"
        );
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        Ok(())
    }
}

#[test]
fn signed_invalid_ports_preserve_native_diagnostics() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for port in ["-1", "65536", "-9223372036854775808", "9223372036854775807"] {
        let output = fixture.command().arg(format!("--port={port}")).output()?;
        fixture.native(&output)?;
        assert_eq!(
            output.stderr,
            format!("ERR: listen tcp: address {port}: invalid port\n").as_bytes()
        );
    }
    Ok(())
}

#[test]
fn store_failure_precedes_invalid_port_and_bind_collision_is_native() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fs::create_dir(&fixture.store)?;
    let output = fixture.command().arg("--port=-1").output()?;
    fixture.native(&output)?;
    assert!(output.stderr.starts_with(b"ERR: loading store from "));
    assert!(
        !output
            .stderr
            .windows(12)
            .any(|part| part == b"invalid port")
    );
    fs::remove_dir(&fixture.store)?;

    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let output = fixture.command().arg(format!("--port={port}")).output()?;
    fixture.native(&output)?;
    assert!(
        output
            .stderr
            .starts_with(format!("ERR: listen tcp 127.0.0.1:{port}: bind: ").as_bytes())
    );
    Ok(())
}

#[cfg(unix)]
mod unix {
    use super::*;
    use filelock_rs::filelock::{self, PathLock};
    use std::{
        fmt::Write as _,
        io::{Read, Write},
        net::{SocketAddr, TcpStream},
        path::Path,
        process::{Child, Stdio},
        time::{Duration, Instant},
    };

    struct Server {
        child: Child,
        // Drop kills and reaps the server before releasing this external lock.
        store_lock: Option<PathLock>,
    }
    impl Server {
        fn start(fixture: &Fixture) -> io::Result<(Self, String)> {
            let stdout = fixture.root.path().join("dashboard.stdout");
            let stderr = fixture.root.path().join("dashboard.stderr");
            let mut server = Self {
                child: fixture
                    .command()
                    .arg("--port=0")
                    .stdin(Stdio::null())
                    .stdout(fs::File::create(&stdout)?)
                    .stderr(fs::File::create(&stderr)?)
                    .spawn()?,
                store_lock: None,
            };
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let output = fs::read_to_string(&stdout)?;
                if let Some((line, _)) = output.split_once('\n') {
                    return Ok((server, line.to_owned()));
                }
                if let Some(status) = server.child.try_wait()? {
                    return Err(io::Error::other(format!(
                        "dashboard exited before publishing URL: {status}; stderr={:?}",
                        fs::read(&stderr)?
                    )));
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("dashboard URL timeout; stderr={:?}", fs::read(&stderr)?),
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn interrupt(&mut self) -> io::Result<()> {
            // SAFETY: the owned, unreaped child PID cannot have been reused.
            if unsafe { libc::kill(self.child.id() as i32, libc::SIGINT) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let deadline = Instant::now() + Duration::from_secs(7);
            loop {
                if let Some(status) = self.child.try_wait()? {
                    assert!(status.success(), "dashboard interrupt: {status}");
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "dashboard did not stop",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    impl Drop for Server {
        fn drop(&mut self) {
            if self.child.try_wait().ok().flatten().is_none() {
                let _ = self.child.kill();
            }
            let _ = self.child.wait();
            if let Some(mut lock) = self.store_lock.take() {
                let _ = lock.release();
            }
        }
    }

    fn request(
        address: &SocketAddr,
        method: &str,
        path: &str,
        token: &str,
        body: &[u8],
    ) -> io::Result<TcpStream> {
        let mut connection = TcpStream::connect_timeout(address, Duration::from_secs(2))?;
        connection.set_read_timeout(Some(Duration::from_secs(2)))?;
        connection.set_write_timeout(Some(Duration::from_secs(2)))?;
        write!(
            connection,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nX-Dashboard-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        connection.write_all(body)?;
        Ok(connection)
    }

    fn assert_pending(connection: &mut TcpStream, label: &str) -> io::Result<()> {
        connection.set_read_timeout(Some(Duration::from_millis(200)))?;
        let mut byte = [0];
        match connection.read(&mut byte) {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(())
            }
            result => Err(io::Error::other(format!(
                "{label} must remain blocked by the held store lock: read={result:?}, byte={byte:?}"
            ))),
        }
    }

    fn assert_lock_held(path: &Path) -> io::Result<()> {
        let mut probe = filelock::LockFile::open(path).map_err(io::Error::other)?;
        let result = filelock::try_lock(&probe);
        probe.close().map_err(io::Error::other)?;
        assert!(
            matches!(result, Err(filelock::Error::Locked)),
            "external store lock must remain held: {result:?}"
        );
        Ok(())
    }

    #[test]
    fn ephemeral_server_serves_embedded_ui_and_ctrl_c_closes_listener() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let (mut server, line) = Server::start(&fixture)?;
        let url = line
            .trim_end()
            .strip_prefix("url: http://")
            .expect("dashboard URL");
        let (address, token) = url.split_once("/#").expect("token fragment");
        assert_eq!(token.len(), 32);
        assert!(
            token
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || (b'2'..=b'7').contains(&byte))
        );
        let address: SocketAddr = address.parse().map_err(io::Error::other)?;
        assert_eq!(address.ip(), std::net::Ipv4Addr::LOCALHOST);
        let mut connection = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        connection.set_read_timeout(Some(Duration::from_secs(2)))?;
        connection.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut response = Vec::new();
        connection.read_to_end(&mut response)?;
        assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
        let separator = response
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .expect("HTTP headers");
        assert_eq!(
            &response[separator + 4..],
            include_bytes!("../../../cmd/cron-person/dashboard-assets/index.html")
        );
        assert!(native_support::receipt_is_empty(&fixture.fallback)?);
        server.interrupt()?;
        assert!(TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_err());
        Ok(())
    }

    #[test]
    fn ctrl_c_exits_while_mutation_waits_on_an_externally_held_store_lock() -> io::Result<()> {
        let fixture = Fixture::new()?;
        let directory = fixture.root.path().join("project");
        fs::create_dir(&directory)?;
        fs::write(directory.join(".cronrc"), "@daily true\n")?;
        let (mut server, line) = Server::start(&fixture)?;
        let url = line.strip_prefix("url: http://").expect("dashboard URL");
        let (address, token) = url.split_once("/#").expect("token fragment");
        let address: SocketAddr = address.parse().map_err(io::Error::other)?;
        let mut query = String::new();
        for byte in directory.as_os_str().as_encoded_bytes() {
            write!(query, "%{byte:02X}").map_err(io::Error::other)?;
        }
        let path = format!("/api/document?dir={query}");
        let mut response = Vec::new();
        request(&address, "GET", &path, token, b"")?.read_to_end(&mut response)?;
        assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
        let separator = response
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .expect("HTTP headers");
        let mut document: serde_json::Value =
            serde_json::from_slice(&response[separator + 4..]).map_err(io::Error::other)?;
        document["status"] = "denied".into();
        let body = serde_json::to_vec(&document).map_err(io::Error::other)?;

        // The genuine document retains the absolute directory and revision;
        // a status-only body would fail validation before reaching Store::deny.
        let lock_path = fixture.store.with_extension("json.lock");
        server.store_lock = Some(filelock::lock_path(&lock_path).map_err(io::Error::other)?);
        assert_lock_held(&lock_path)?;
        let mut mutation = request(&address, "POST", &path, token, &body)?;
        assert_pending(&mut mutation, "authorization mutation")?;
        let mut queued = request(&address, "GET", "/api/directories", token, b"")?;
        assert_pending(&mut queued, "serialized directories request")?;

        let mut response = Vec::new();
        request(&address, "GET", "/", "", b"")?.read_to_end(&mut response)?;
        assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert!(native_support::receipt_is_empty(&fixture.fallback)?);
        server.interrupt()?;
        // A fresh descriptor proves the lock was not released to let either
        // request finish or to make runtime shutdown appear bounded.
        assert_lock_held(&lock_path)?;
        assert!(native_support::receipt_is_empty(&fixture.fallback)?);
        assert!(TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_err());
        drop((mutation, queued));
        server
            .store_lock
            .take()
            .expect("held external store lock")
            .release()
            .map_err(io::Error::other)?;
        Ok(())
    }
}
