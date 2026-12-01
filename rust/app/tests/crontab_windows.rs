//! Exercise Windows CLI sync/uninstall through real batch crontab processes.

#[cfg(windows)]
mod windows {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        process::{Command, Output, Stdio},
    };
    use store_rs::store::Store;

    struct Fixture {
        root: tempfile::TempDir,
        home: PathBuf,
        tools: PathBuf,
        store: PathBuf,
        config: PathBuf,
        backing: PathBuf,
        calls: PathBuf,
        fallback: PathBuf,
    }

    impl Fixture {
        fn new() -> io::Result<Self> {
            let root = tempfile::tempdir()?;
            let home = root.path().join("home ñ");
            let tools = root.path().join("tools ñ");
            fs::create_dir(&home)?;
            fs::create_dir(&tools)?;
            fs::write(home.join(".cronrc"), "# discovery boundary\n")?;
            // Use the actual native cmd/PowerShell processes. The helper copies
            // bytes through standard input without line or encoding conversion.
            let script = concat!(
                "@echo off\r\n",
                ">> \"%CALLS%\" echo %1\r\n",
                "if \"%1\"==\"-l\" goto read\r\n",
                "if \"%FAULT%\"==\"write\" (echo install failed 1>&2 & exit /b 9)\r\n",
                "if \"%FAULT%\"==\"write-high\" (echo install failed 1>&2 & exit /b 74565)\r\n",
                "\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -NonInteractive -Command \"$f=[IO.File]::Open($env:BACKING,[IO.FileMode]::Create);try{[Console]::OpenStandardInput().CopyTo($f)}finally{$f.Dispose()}\"\r\n",
                "exit /b %ERRORLEVEL%\r\n",
                ":read\r\n",
                "if \"%FAULT%\"==\"read\" (echo read failed 1>&2 & exit /b 7)\r\n",
                "if \"%FAULT%\"==\"read-high\" (echo read failed 1>&2 & exit /b 74565)\r\n",
                "type \"%BACKING%\"\r\n",
                "exit /b %ERRORLEVEL%\r\n",
            );
            fs::write(tools.join("crontab.cmd"), script)?;
            Ok(Self {
                store: root.path().join("state/allowed.json"),
                config: root.path().join("configuration/config.json"),
                backing: root.path().join("backing"),
                calls: root.path().join("calls"),
                fallback: root.path().join("fallback"),
                home,
                tools,
                root,
            })
        }

        fn binary(native: bool) -> PathBuf {
            if native {
                env!("CARGO_BIN_EXE_cron-person").into()
            } else {
                std::env::var_os("CRON_PERSON_GO_REFERENCE")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../../bin/cron-person-go-reference")
                    })
            }
        }

        fn command(&self, native: bool, args: &[&str], agent: &str, fault: &str) -> Command {
            let mut command = Command::new(Self::binary(native));
            command
                .arg("--store")
                .arg(&self.store)
                .arg("--config")
                .arg(&self.config)
                .args(args)
                .current_dir(&self.home)
                .env("HOME", &self.home)
                .env("USERPROFILE", &self.home)
                .env("AGENT", agent)
                .env("FAULT", fault)
                .env("PATH", &self.tools)
                .env("PATHEXT", ".CMD;.EXE")
                .env("BACKING", &self.backing)
                .env("CALLS", &self.calls)
                .env_remove("RUST_ANYTHING_UNIT_CRONTAB")
                .env("RUST_ANYTHING_FALLBACK_LOG", &self.fallback)
                .stdin(Stdio::null());
            if native {
                command.env(
                    "CRON_PERSON_GO_REFERENCE",
                    self.root.path().join("absent-original"),
                );
            }
            command
        }

        fn normalize(bytes: &[u8], native: bool) -> String {
            let binary = Self::binary(native);
            let canonical = binary.canonicalize().expect("actual fixture binary");
            let mut text =
                String::from_utf8(bytes.to_vec()).expect("UTF-8 fixture paths and output");
            for path in [canonical, binary] {
                let value = path.to_str().expect("UTF-8 fixture binary path");
                // canonicalize's extended Windows prefix is not part of the
                // executable path returned by GetModuleFileNameW.
                text = text.replace(value, "[EXE]");
                text = text.replace(value.strip_prefix("\\\\?\\").unwrap_or(value), "[EXE]");
            }
            text
        }

        fn reset(&self, initial: &[u8]) -> io::Result<()> {
            fs::write(&self.backing, initial)?;
            fs::write(&self.calls, b"")?;
            fs::write(&self.fallback, b"")
        }

        fn compare(
            &self,
            args: &[&str],
            agent: &str,
            initial: &[u8],
            fault: &str,
        ) -> io::Result<Output> {
            self.reset(initial)?;
            let expected = self.command(false, args, agent, fault).output()?;
            let installed = fs::read(&self.backing)?;
            let calls = fs::read(&self.calls)?;
            self.reset(initial)?;
            let actual = self.command(true, args, agent, fault).output()?;
            assert_eq!(actual.status, expected.status, "{args:?}/{fault}");
            assert_eq!(
                Self::normalize(&actual.stdout, true),
                Self::normalize(&expected.stdout, false)
            );
            assert_eq!(actual.stderr, expected.stderr, "{args:?}/{fault}");
            assert_eq!(
                Self::normalize(&fs::read(&self.backing)?, true),
                Self::normalize(&installed, false)
            );
            assert_eq!(fs::read(&self.calls)?, calls, "actual crontab calls");
            assert!(fs::read(&self.fallback)?.is_empty(), "Go fallback invoked");
            Ok(actual)
        }

        fn approve(&self) -> io::Result<()> {
            let project = self.home.join("project ñ");
            fs::create_dir(&project)?;
            fs::write(project.join(".cronrc"), "@daily echo portable\n")?;
            Store::new(&self.store)
                .and_then(|store| store.allow(&project))
                .map(|_| ())
                .map_err(io::Error::other)
        }
    }

    const PERSONAL: &[u8] = b"# personal\r\n0 0 * * * echo existing\r\n";

    #[test]
    fn sync_and_uninstall_preserve_output_installed_bytes_and_personal_entries() -> io::Result<()> {
        let fixture = Fixture::new()?;
        fixture.approve()?;
        for agent in ["0", "1", " YES "] {
            let installed = fixture.compare(&["crontab", "sync"], agent, PERSONAL, "")?;
            assert!(installed.status.success());
            let current = fs::read(&fixture.backing)?;
            assert!(current.starts_with(PERSONAL));
            assert_eq!(fs::read(&fixture.calls)?, b"-l\r\n-\r\n");
            let removed = fixture.compare(&["crontab", "uninstall"], agent, &current, "")?;
            assert!(removed.status.success());
            assert_eq!(fs::read(&fixture.backing)?, [PERSONAL, b"\n"].concat());
        }
        Ok(())
    }

    #[test]
    fn native_child_failures_preserve_full_dword_status_and_diagnostics() -> io::Result<()> {
        let fixture = Fixture::new()?;
        fixture.approve()?;
        for action in ["sync", "uninstall"] {
            for (fault, status) in [
                ("read", 7),
                ("write", 9),
                ("read-high", 74565),
                ("write-high", 74565),
            ] {
                let actual = fixture.compare(&["crontab", action], "1", PERSONAL, fault)?;
                assert_eq!(actual.status.code(), Some(status));
                assert_eq!(fs::read(&fixture.backing)?, PERSONAL);
            }
        }
        Ok(())
    }

    #[test]
    fn invalid_configuration_stops_sync_and_uninstall_does_not_read_authorization() -> io::Result<()>
    {
        let fixture = Fixture::new()?;
        fixture.approve()?;
        fs::create_dir_all(fixture.config.parent().expect("configuration parent"))?;
        fs::write(&fixture.config, b"{")?;
        assert!(
            !fixture
                .compare(&["crontab", "sync"], "0", PERSONAL, "")?
                .status
                .success()
        );
        assert!(fs::read(&fixture.calls)?.is_empty());
        fs::write(&fixture.store, b"{")?;
        assert!(
            fixture
                .compare(&["crontab", "uninstall"], "1", PERSONAL, "")?
                .status
                .success()
        );
        Ok(())
    }
}
