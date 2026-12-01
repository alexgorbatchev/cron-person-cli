//! Recorded POSIX fixture protocol, derived from reference/fixture.mjs and cli-run.mjs.
//! The caller owns timeout supervision of this process group. This module creates
//! no session or process group; detached target sessions remain the target's concern.

use std::{
    error::Error as StdError,
    ffi::OsString,
    fmt, io,
    path::{Path, PathBuf},
    process::Output,
    sync::atomic::AtomicI32,
};

pub type Result<T> = std::result::Result<T, Error>;

/// Driver failures retain actual partial output for the owning process boundary.
#[derive(Debug)]
pub struct Error {
    source: Box<dyn StdError + Send + Sync>,
    cleanup: Option<io::Error>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Error {
    #[cfg(unix)]
    fn with_output(mut self, output: &Output) -> Self {
        self.stdout.clone_from(&output.stdout);
        self.stderr.clone_from(&output.stderr);
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.source)?;
        if let Some(error) = &self.cleanup {
            write!(f, "; removing owned fixture: {error}")?;
        }
        Ok(())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(self.source.as_ref())
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self {
            source: Box::new(source),
            cleanup: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(source: serde_json::Error) -> Self {
        Self {
            source: Box::new(source),
            cleanup: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }
    }
}

#[cfg(unix)]
fn invalid(message: impl Into<String>) -> Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into()).into()
}

/// Execute the selected binary in an owned fixture beneath the current sandbox.
///
/// Stdin and the process group are inherited; stdout/stderr are captured as bytes.
/// Nonzero target statuses are successful observations. Setup, launch, read, wait,
/// identity, observation-write and cleanup failures are returned. The caller must
/// bound the entire driver process, including output-draining descendants.
// Independent consumers select the entry point matching their capture policy.
#[allow(dead_code)]
pub fn run(executable: &Path, args: &[OsString], aliases: &[PathBuf]) -> Result<Output> {
    run_with_cancellation(executable, args, aliases, &AtomicI32::new(0))
}

/// As `run`, with a caller-owned signal recorder. The recorder may contain only
/// zero, SIGTERM or SIGINT; it must remain available throughout the invocation.
#[allow(dead_code)]
pub fn run_with_cancellation(
    executable: &Path,
    args: &[OsString],
    aliases: &[PathBuf],
    pending: &AtomicI32,
) -> Result<Output> {
    run_with_capture(executable, args, aliases, pending, None)
}

/// As `run_with_cancellation`, optionally spooling unmodified pipe chunks before
/// completion. The existing absolute directory must resolve outside the working
/// sandbox. Exclusive owner-only files remain available after failures or KILL;
/// their raw bytes are separate from the normalized returned observations.
pub fn run_with_capture(
    executable: &Path,
    args: &[OsString],
    aliases: &[PathBuf],
    pending: &AtomicI32,
    capture: Option<&Path>,
) -> Result<Output> {
    #[cfg(unix)]
    {
        posix::run(executable, args, aliases, pending, capture)
    }
    #[cfg(not(unix))]
    {
        let _ = (executable, args, aliases, pending, capture);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the recorded CLI fixture protocol requires POSIX shell and file modes",
        )
        .into())
    }
}

#[cfg(unix)]
mod posix {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use sha2::{Digest as _, Sha256};
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _},
        path::Component,
        process::{Child, Command, Stdio},
        sync::atomic::Ordering,
        thread,
    };

    const CRON_TEXT: &str = "# Fixture\nGREETING=\"hello world\"\n* * * * * printf \"%s\\n\" \"$GREETING\"\n@daily echo daily\n";
    const CRONTAB: &str = "#!/bin/sh\nif [ \"$1\" = \"-l\" ]; then cat \"$FIXTURE_CRONTAB\"; else cat \"$1\" > \"$FIXTURE_CRONTAB\"; fi\n";

    struct Fixture {
        root: PathBuf,
        home: PathBuf,
        project: PathBuf,
        state: PathBuf,
        config: PathBuf,
    }

    fn text(path: &Path) -> Result<&str> {
        path.to_str()
            .ok_or_else(|| invalid(format!("fixture path is not UTF-8: {path:?}")))
    }

    fn absolute(path: &Path) -> Result<PathBuf> {
        let joined = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let mut result = PathBuf::new();
        for component in joined.components() {
            match component {
                Component::ParentDir => {
                    result.pop();
                }
                Component::CurDir => {}
                other => result.push(other.as_os_str()),
            }
        }
        Ok(result)
    }

    fn mkdir(path: &Path) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }

    fn write(path: &Path, bytes: impl AsRef<[u8]>, mode: u32) -> Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| invalid("fixture file has no parent"))?;
        mkdir(parent)?;
        fs::write(path, bytes)?;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
        Ok(())
    }

    fn quoted(value: &str) -> Result<String> {
        Ok(serde_json::to_string(value)?)
    }

    fn task_id(dir: &str, command: &str) -> String {
        let mut digest = Sha256::new();
        digest.update(dir.as_bytes());
        digest.update([0]);
        digest.update(command.as_bytes());
        format!("{:x}", digest.finalize())[..12].to_owned()
    }

    fn setup(root: &Path, scenario: &str) -> Result<Fixture> {
        let f = Fixture {
            root: root.to_path_buf(),
            home: root.join("home"),
            project: root.join("home/project"),
            state: root.join("state"),
            config: root.join("config"),
        };
        mkdir(&f.project)?;
        let cron = f.project.join(".cronrc");
        write(&cron, CRON_TEXT, 0o600)?;
        let store = f.state.join("cron-person/allowed.json");
        if matches!(
            scenario,
            "allowed" | "changed" | "invalid" | "missing" | "orphan" | "config-invalid" | "history"
        ) {
            let hash = format!("{:x}", Sha256::digest(CRON_TEXT.as_bytes()));
            let value = format!(
                "[\n  {{\n    \"dir\": {},\n    \"path\": {},\n    \"hash\": {},\n    \"allowed_at\": \"2026-01-01T00:00:00Z\"\n  }}\n]\n",
                quoted(text(&f.project)?)?,
                quoted(text(&cron)?)?,
                quoted(&hash)?,
            );
            write(&store, value, 0o600)?;
        }
        match scenario {
            "changed" => write(&cron, format!("{CRON_TEXT}# changed\n"), 0o600)?,
            "invalid" => write(&cron, "bad schedule\n", 0o600)?,
            "missing" | "no-file" => fs::remove_file(&cron)?,
            "orphan" => fs::remove_dir_all(&f.project)?,
            "corrupt-store" => write(&store, "not json\n", 0o600)?,
            "config-invalid" => write(
                &f.config.join("cron-person/config.json"),
                "{\"unknown\":true}\n",
                0o600,
            )?,
            _ => {}
        }
        write(
            &root.join("crontab"),
            "# unrelated user entry\n0 0 * * * echo existing\n",
            0o600,
        )?;
        write(&root.join("bin/crontab"), CRONTAB, 0o700)?;
        if scenario == "history" {
            let dir = text(&f.project)?;
            let command = "echo recorded";
            let id = task_id(dir, command);
            let run = "20260101T000000.000000Z-01020304";
            let base = f.state.join("cron-person/runs").join(&id);
            write(
                &base.join("task.json"),
                format!(
                    "{{\"dir\":{},\"command\":{}}}\n",
                    quoted(dir)?,
                    quoted(command)?
                ),
                0o600,
            )?;
            write(
                &base.join(run).join("meta.json"),
                format!(
                    "{{\"id\":{run_json},\"task_id\":{id_json},\"dir\":{dir_json},\"command\":{command_json},\"trigger\":\"manual\",\"status\":\"succeeded\",\"started_at\":\"2026-01-01T00:00:00Z\",\"finished_at\":\"2026-01-01T00:00:01Z\",\"exit_code\":0}}\n",
                    run_json = quoted(run)?,
                    id_json = quoted(&id)?,
                    dir_json = quoted(dir)?,
                    command_json = quoted(command)?,
                ),
                0o600,
            )?;
            write(
                &base.join(run).join("output.log"),
                "[out] first\n[err] second\n",
                0o600,
            )?;
            write(&base.join(run).join("run.lock"), "", 0o600)?;
        }
        Ok(f)
    }

    fn command(f: &Fixture, executable: &Path, args: &[OsString], orphan: bool) -> Command {
        let mut path = OsString::from(f.root.join("bin"));
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_else(|| "undefined".into()));
        let mut command = Command::new(executable);
        command
            .args(args)
            .current_dir(if orphan { &f.home } else { &f.project })
            .env("HOME", &f.home)
            .env("USERPROFILE", &f.home)
            .env("XDG_STATE_HOME", &f.state)
            .env("XDG_CONFIG_HOME", &f.config)
            .env("SHELL", "/bin/sh")
            .env("TZ", "UTC")
            .env("PATH", path)
            .env("FIXTURE_CRONTAB", f.root.join("crontab"))
            .stdin(Stdio::inherit())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn handoff_pending(
        child: &mut Child,
        pending: &AtomicI32,
        forwarded: &mut i32,
    ) -> io::Result<()> {
        let signal = pending.load(Ordering::SeqCst);
        if signal == 0 || signal == *forwarded {
            return Ok(());
        }
        if signal != libc::SIGTERM && signal != libc::SIGINT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid replay cancellation signal",
            ));
        }
        let pid = libc::pid_t::try_from(child.id())
            .ok()
            .filter(|pid| *pid > 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid owned child PID"))?;
        // SAFETY: the positive PID belongs to this unreaped Child. No signal is
        // sent to the driver's inherited process group. Checking after spawn
        // also covers a recorded signal during fork/exec, before target startup.
        if unsafe { libc::kill(pid, signal) } == 0 {
            *forwarded = signal;
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) && child.try_wait()?.is_some() {
            *forwarded = signal;
            return Ok(());
        }
        Err(error)
    }

    fn capture_files(capture: Option<&Path>, work: &Path) -> Result<[Option<fs::File>; 2]> {
        let Some(directory) = capture else {
            return Ok([None, None]);
        };
        if !directory.is_absolute() {
            return Err(invalid("raw capture directory must be absolute"));
        }
        let directory = directory.canonicalize()?;
        if !directory.is_dir() || directory.starts_with(work.canonicalize()?) {
            return Err(invalid(
                "raw capture directory must be outside the working sandbox",
            ));
        }
        let open = |name: &str| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(directory.join(name))
        };
        Ok([Some(open("raw.stdout")?), Some(open("raw.stderr")?)])
    }

    fn read_capture(
        pipe: &mut dyn io::Read,
        mut spool: Option<&mut dyn io::Write>,
    ) -> (Vec<u8>, io::Result<()>) {
        let mut bytes = Vec::new();
        let mut buffer = [0; 8192];
        let mut failure = None;
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let chunk = &buffer[..count];
                    bytes.extend_from_slice(chunk);
                    if let Some(writer) = spool.as_mut()
                        && let Err(error) = writer.write_all(chunk)
                    {
                        // Preserve the error while continuing to drain actual target bytes.
                        failure = Some(io::Error::new(
                            error.kind(),
                            format!("writing raw capture: {error}"),
                        ));
                        spool = None;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return (
                        bytes,
                        Err(match failure {
                            Some(previous) => io::Error::new(
                                previous.kind(),
                                format!("{previous}; reading target pipe: {error}"),
                            ),
                            None => error,
                        }),
                    );
                }
            }
        }
        (bytes, failure.map_or(Ok(()), Err))
    }

    fn capture(
        command: Command,
        pending: &AtomicI32,
        files: [Option<fs::File>; 2],
    ) -> Result<Output> {
        capture_with_spawn(command, pending, files, Command::spawn)
    }

    fn capture_with_spawn(
        mut command: Command,
        pending: &AtomicI32,
        [mut out_file, mut err_file]: [Option<fs::File>; 2],
        spawn: impl FnOnce(&mut Command) -> io::Result<Child>,
    ) -> Result<Output> {
        // Inherit the driver's process group, so the outer replay supervisor owns
        // both processes. A new group here would escape its timeout signal.
        if pending.load(Ordering::SeqCst) != 0 {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "recorded CLI cancelled before target spawn",
            )
            .into());
        }
        let mut child = spawn(&mut command)?;
        let mut forwarded = 0;
        let mut handoff_error = handoff_pending(&mut child, pending, &mut forwarded).err();
        if let Some(error) = &mut handoff_error {
            let kill = child.kill();
            *error = io::Error::new(
                error.kind(),
                format!("handing cancellation to fixture target: {error}; kill={kill:?}"),
            );
        }
        let out = child.stdout.take();
        let err = child.stderr.take();
        let (Some(mut out), Some(mut err)) = (out, err) else {
            let kill = child.kill();
            let wait = child.wait();
            return Err(invalid(format!(
                "missing target capture pipes; kill={kill:?}, wait={wait:?}"
            )));
        };
        thread::scope(|scope| {
            let out_reader = scope.spawn(|| {
                read_capture(
                    &mut out,
                    out_file.as_mut().map(|file| file as &mut dyn io::Write),
                )
            });
            let err_reader = scope.spawn(|| {
                read_capture(
                    &mut err,
                    err_file.as_mut().map(|file| file as &mut dyn io::Write),
                )
            });
            // The recorder may run on another caller thread after the immediate
            // post-spawn check. Keep handing off that first pending signal while
            // the directly owned target is alive; never repeat an accepted signal.
            let mut status = loop {
                if handoff_error.is_none()
                    && let Err(error) = handoff_pending(&mut child, pending, &mut forwarded)
                {
                    let kill = child.kill();
                    handoff_error = Some(io::Error::new(
                        error.kind(),
                        format!("handing cancellation to fixture target: {error}; kill={kill:?}"),
                    ));
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Err(error) => break Err(error),
                    Ok(None) => thread::sleep(std::time::Duration::from_millis(2)),
                }
            };
            if let Err(error) = status {
                let kill = child.kill();
                let reap = child.wait();
                status = Err(io::Error::new(
                    error.kind(),
                    format!("waiting for fixture target: {error}; kill={kill:?}; reap={reap:?}"),
                ));
            }
            let stdout = out_reader.join();
            let stderr = err_reader.join();
            let (stdout, out_error) = stdout.map_err(|_| invalid("stdout reader panicked"))?;
            let (stderr, err_error) = stderr.map_err(|_| invalid("stderr reader panicked"))?;
            match (status, out_error, err_error, handoff_error) {
                (Ok(status), Ok(_), Ok(_), None) => Ok(Output {
                    status,
                    stdout,
                    stderr,
                }),
                (status, out_error, err_error, handoff_error) => {
                    let mut failure = Error::from(
                        handoff_error
                            .or(status.err())
                            .or(out_error.err())
                            .or(err_error.err())
                            .ok_or_else(|| invalid("missing target I/O error"))?,
                    );
                    failure.stdout = stdout;
                    failure.stderr = stderr;
                    Err(failure)
                }
            }
        })
    }

    fn field<'a>(value: &'a serde_json::Value, name: &str) -> Result<&'a str> {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid(format!("recorded identity field {name} is not a string")))
    }

    fn identity(identities: &mut Vec<(String, String)>, before: &str, after: String) {
        if let Some((_, value)) = identities.iter_mut().find(|(key, _)| key == before) {
            *value = after;
        } else {
            identities.push((before.to_owned(), after));
        }
    }

    fn run_id_valid(value: &str) -> bool {
        let bytes = value.as_bytes();
        bytes.len() == 32
            && bytes[8] == b'T'
            && bytes[15] == b'.'
            && bytes[22] == b'Z'
            && bytes[23] == b'-'
            && bytes[..8]
                .iter()
                .chain(&bytes[9..15])
                .chain(&bytes[16..22])
                .all(u8::is_ascii_digit)
            && bytes[24..]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    }

    fn validate(
        path: &Path,
        name: &str,
        contents: &str,
        identities: &mut Vec<(String, String)>,
    ) -> Result<()> {
        if name != "task.json" && name != "meta.json" {
            return Ok(());
        }
        let value: serde_json::Value = serde_json::from_str(contents)?;
        let dir = field(&value, "dir")?;
        let command = field(&value, "command")?;
        let id = task_id(dir, command);
        let full = text(path)?;
        if name == "task.json" {
            if !full.ends_with(&format!("/{id}/task.json")) {
                return Err(invalid("incorrect task directory identity"));
            }
            identity(identities, &id, format!("<task:{command}>"));
        } else {
            let task = field(&value, "task_id")?;
            let run = field(&value, "id")?;
            if task != id {
                return Err(invalid("incorrect recorded task identity"));
            }
            if !full.ends_with(&format!("/{task}/{run}/meta.json")) {
                return Err(invalid("incorrect run directory identity"));
            }
            if !run_id_valid(run) {
                return Err(invalid("incorrect run identifier format"));
            }
            identity(identities, task, format!("<task:{command}>"));
            identity(identities, run, "<run-id>".into());
        }
        Ok(())
    }

    fn walk(
        root: &Path,
        path: &Path,
        entries: &mut Vec<String>,
        identities: &mut Vec<(String, String)>,
    ) -> Result<()> {
        let mut names = fs::read_dir(path)?
            .map(|entry| {
                let name = entry?.file_name();
                name.into_string()
                    .map_err(|_| invalid("fixture entry name is not UTF-8"))
            })
            .collect::<Result<Vec<_>>>()?;
        names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for name in names {
            let full = path.join(&name);
            let stat = fs::symlink_metadata(&full)?;
            let kind = if stat.is_dir() {
                "dir"
            } else if stat.file_type().is_symlink() {
                "symlink"
            } else {
                "file"
            };
            let relative = full
                .strip_prefix(root)
                .map_err(|error| invalid(error.to_string()))?;
            let mut item = format!(
                "  {{\n    \"path\": {},\n    \"mode\": {},\n    \"type\": {}",
                quoted(text(relative)?)?,
                stat.permissions().mode() & 0o777,
                quoted(kind)?
            );
            if stat.is_dir() {
                walk(root, &full, entries, identities)?;
            } else if stat.file_type().is_symlink() {
                item.push_str(&format!(
                    ",\n    \"target\": {}",
                    quoted(text(&fs::read_link(&full)?)?)?
                ));
            } else {
                let bytes = fs::read(&full)?;
                if let Ok(contents) = std::str::from_utf8(&bytes) {
                    // TextDecoder's default BOM handling removes the initial UTF-8 BOM.
                    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
                    item.push_str(&format!(",\n    \"text\": {}", quoted(contents)?));
                    validate(&full, &name, contents, identities)?;
                } else {
                    item.push_str(&format!(
                        ",\n    \"base64\": {}",
                        quoted(&STANDARD.encode(&bytes))?
                    ));
                    if name == "task.json" || name == "meta.json" {
                        return Err(invalid("recorded identity file is not UTF-8"));
                    }
                }
            }
            item.push_str("\n  }");
            entries.push(item);
        }
        Ok(())
    }

    fn replace_bytes(bytes: &[u8], before: &[u8], after: &[u8]) -> Vec<u8> {
        if before.is_empty() {
            return bytes.to_vec();
        }
        let mut result = Vec::new();
        let mut start = 0;
        while let Some(index) = bytes[start..]
            .windows(before.len())
            .position(|v| v == before)
        {
            let index = start + index;
            result.extend_from_slice(&bytes[start..index]);
            result.extend_from_slice(after);
            start = index + before.len();
        }
        result.extend_from_slice(&bytes[start..]);
        result
    }

    fn replace_text(value: &str, before: &str, after: &str) -> String {
        // String.replaceAll replacement strings recognize dollar substitutions;
        // Buffer replacement (above) instead inserts literal bytes.
        let mut result = String::new();
        let mut start = 0;
        for (index, _) in value.match_indices(before) {
            result.push_str(&value[start..index]);
            let mut rest = after;
            while let Some(dollar) = rest.find('$') {
                result.push_str(&rest[..dollar]);
                rest = &rest[dollar + 1..];
                match rest.as_bytes().first() {
                    Some(b'$') => {
                        result.push('$');
                        rest = &rest[1..];
                    }
                    Some(b'&') => {
                        result.push_str(before);
                        rest = &rest[1..];
                    }
                    Some(b'`') => {
                        result.push_str(&value[..index]);
                        rest = &rest[1..];
                    }
                    Some(b'\'') => {
                        result.push_str(&value[index + before.len()..]);
                        rest = &rest[1..];
                    }
                    _ => result.push('$'),
                }
            }
            result.push_str(rest);
            start = index + before.len();
        }
        result.push_str(&value[start..]);
        result
    }

    fn observe(
        f: &Fixture,
        executable: &Path,
        aliases: &[PathBuf],
        output: &mut Output,
    ) -> Result<String> {
        let mut entries = Vec::new();
        let mut identities = Vec::new();
        walk(&f.root, &f.root, &mut entries, &mut identities)?;
        let mut replacements = Vec::new();
        for path in std::iter::once(executable).chain(aliases.iter().map(PathBuf::as_path)) {
            let path = absolute(path)?;
            let value = text(&path)?.to_owned();
            if !replacements.iter().any(|(key, _)| key == &value) {
                replacements.push((value, "[EXE]".to_owned()));
            }
        }
        replacements.extend(identities);
        let mut observations = format!("[\n{}\n]\n", entries.join(",\n"));
        for (before, after) in replacements {
            observations = replace_text(&observations, &before, &after);
            output.stdout = replace_bytes(&output.stdout, before.as_bytes(), after.as_bytes());
            output.stderr = replace_bytes(&output.stderr, before.as_bytes(), after.as_bytes());
        }
        Ok(observations)
    }

    pub(super) fn run(
        executable: &Path,
        args: &[OsString],
        aliases: &[PathBuf],
        pending: &AtomicI32,
        capture_directory: Option<&Path>,
    ) -> Result<Output> {
        let work = std::env::current_dir()?;
        let executable = absolute(executable)?;
        let root = work.join("fixture");
        // Ownership begins only after exclusive creation; never remove a preexisting fixture.
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let result: Result<Output> = (|| {
            let files = capture_files(capture_directory, &work)?;
            let scenario = std::env::var("CRON_FIXTURE").unwrap_or_else(|_| "empty".into());
            let f = setup(&root, &scenario)?;
            let mut output = capture(
                command(&f, &executable, args, scenario == "orphan"),
                pending,
                files,
            )?;
            let observations = observe(&f, &executable, aliases, &mut output)
                .map_err(|error| error.with_output(&output))?;
            fs::write(work.join("observations.json"), observations)
                .map_err(|error| Error::from(error).with_output(&output))?;
            Ok(output)
        })();
        let cleanup = fs::remove_dir_all(&root);
        match (result, cleanup) {
            (Ok(output), Ok(())) => Ok(output),
            (Ok(output), Err(error)) => Err(Error::from(error).with_output(&output)),
            (Err(error), Ok(())) => Err(error),
            (Err(mut error), Err(cleanup)) => {
                error.cleanup = Some(cleanup);
                Err(error)
            }
        }
    }

    #[cfg(test)]
    mod cancellation_tests {
        use super::*;
        use std::{
            os::unix::process::ExitStatusExt as _,
            time::{Duration, Instant},
        };

        #[test]
        fn spool_failure_preserves_partial_file_and_drains_actual_bytes() {
            struct Reader {
                data: io::Cursor<&'static [u8]>,
                fail_at_end: bool,
                interrupted: bool,
            }
            impl io::Read for Reader {
                fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                    if !self.interrupted {
                        self.interrupted = true;
                        return Err(io::Error::from(io::ErrorKind::Interrupted));
                    }
                    let count = buffer.len().min(3);
                    let read = io::Read::read(&mut self.data, &mut buffer[..count])?;
                    if read == 0 && self.fail_at_end {
                        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "reader-fault"));
                    }
                    Ok(read)
                }
            }
            struct Writer(Vec<u8>);
            impl io::Write for Writer {
                fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                    let count = bytes.len().min(2 - self.0.len());
                    if count == 0 {
                        return Err(io::Error::other("spool-fault"));
                    }
                    self.0.extend_from_slice(&bytes[..count]);
                    Ok(count)
                }
                fn flush(&mut self) -> io::Result<()> {
                    Ok(())
                }
            }
            for fail_at_end in [false, true] {
                let mut input = Reader {
                    data: io::Cursor::new(b"actual\0\xffbytes"),
                    fail_at_end,
                    interrupted: false,
                };
                let mut spool = Writer(Vec::new());
                let (bytes, result) = read_capture(&mut input, Some(&mut spool));
                assert_eq!(bytes, b"actual\0\xffbytes");
                assert_eq!(spool.0, b"ac");
                let message = result.unwrap_err().to_string();
                assert!(message.contains("spool-fault"));
                assert_eq!(message.contains("reader-fault"), fail_at_end);
            }
        }

        #[test]
        fn read_failure_preserves_the_same_raw_and_memory_prefix() {
            struct Reader(bool);
            impl io::Read for Reader {
                fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                    if self.0 {
                        return Err(io::Error::other("read-fault"));
                    }
                    self.0 = true;
                    buffer[..3].copy_from_slice(b"a\0\xff");
                    Ok(3)
                }
            }
            let mut spool = Vec::new();
            let (bytes, result) = read_capture(&mut Reader(false), Some(&mut spool));
            assert_eq!(bytes, b"a\0\xff");
            assert_eq!(spool, bytes);
            assert_eq!(result.unwrap_err().to_string(), "read-fault");
        }

        #[test]
        fn already_pending_cancellation_never_calls_spawn() {
            for signal in [libc::SIGTERM, libc::SIGINT] {
                let pending = AtomicI32::new(signal);
                let command = Command::new("/owned-missing-cancellation-target");
                let error = capture_with_spawn(command, &pending, [None, None], |_| {
                    panic!("pending cancellation must prevent target creation")
                })
                .unwrap_err();
                assert!(error.to_string().contains("cancelled before target spawn"));
                assert!(error.stdout.is_empty());
                assert!(error.stderr.is_empty());
            }
        }

        #[test]
        fn cancellation_inside_spawn_transition_reaches_only_owned_child() {
            for signal in [libc::SIGTERM, libc::SIGINT] {
                let work = tempfile::tempdir().unwrap();
                let ready = work.path().join("ready");
                let pending = AtomicI32::new(0);
                let mut command = Command::new("/bin/sh");
                command
                    .args(["-c", "printf ready; : > \"$1\"; exec /bin/sleep 30", "--"])
                    .arg(&ready)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let output = capture_with_spawn(command, &pending, [None, None], |command| {
                    let mut child = command.spawn()?;
                    let deadline = Instant::now() + Duration::from_secs(5);
                    loop {
                        let exists = ready.try_exists();
                        if matches!(exists, Ok(true)) {
                            break;
                        }
                        if exists.is_err() || Instant::now() >= deadline {
                            let kill = child.kill();
                            let reap = child.wait();
                            return Err(io::Error::other(format!(
                                "target readiness failed: {exists:?}; kill={kill:?}; reap={reap:?}"
                            )));
                        }
                        thread::sleep(Duration::from_millis(2));
                    }
                    // Deterministically inject after the pre-spawn check while the
                    // spawn transition still owns the newly created real child.
                    pending.store(signal, Ordering::SeqCst);
                    Ok(child)
                })
                .unwrap();
                assert_eq!(output.status.signal(), Some(signal));
                assert_eq!(output.stdout, b"ready");
                assert!(output.stderr.is_empty());
            }
        }
    }
}
