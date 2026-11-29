//! Execute from the exact authorized bytes, with optional non-blocking history.
use crate::process::Group;
use cronrc_rs::port::native;
use filelock_rs::filelock;
use history_rs::history::{self, GoString, Log, Recording, Retention, StartOptions, TaskError};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fmt,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use store_rs::store::{self, DirStatus, Store};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::watch,
    time::{self, Instant},
};

pub const DEFAULT_GRACE: Duration = Duration::from_secs(10);
/// Shared writers serialize stdout and stderr even when both use the same sink.
pub type Output = Arc<Mutex<dyn Write + Send>>;
#[derive(Clone, Debug)]
pub struct Context {
    sender: watch::Sender<bool>,
}
impl Default for Context {
    fn default() -> Self {
        Self {
            sender: watch::channel(false).0,
        }
    }
}
impl Context {
    pub fn cancel(&self) {
        self.sender.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.sender.borrow()
    }
    async fn cancelled(&self) {
        let mut rx = self.sender.subscribe();
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                return;
            }
        }
    }
}
#[derive(Debug)]
pub enum Cause {
    Store(store::Error),
    History(history::Error),
    Io(io::Error),
    Exit(i64),
    Signal(i32),
    Cancelled,
    Message,
}
/// Error bytes remain lossless. Process exit and cancellation remain typed.
#[derive(Debug)]
pub struct Error {
    pub causes: Vec<Cause>,
    bytes: Vec<u8>,
}
impl Error {
    fn new(bytes: impl Into<Vec<u8>>, cause: Cause) -> Self {
        Self {
            bytes: bytes.into(),
            causes: vec![cause],
        }
    }
    pub(crate) fn message(bytes: impl Into<Vec<u8>>) -> Self {
        Self::new(bytes, Cause::Message)
    }
    pub(crate) fn context(mut self, prefix: impl AsRef<[u8]>) -> Self {
        self.bytes = [prefix.as_ref(), b": ", &self.bytes].concat();
        self
    }
    pub(crate) fn join(errors: impl IntoIterator<Item = Self>) -> Result<(), Self> {
        let mut all = errors.into_iter();
        let Some(mut out) = all.next() else {
            return Ok(());
        };
        for error in all {
            out = out.append(error);
        }
        Err(out)
    }
    pub(crate) fn append(mut self, error: Self) -> Self {
        self.bytes.push(b'\n');
        self.bytes.extend(error.bytes);
        self.causes.extend(error.causes);
        self
    }
    pub fn error_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn exit_code(&self) -> Option<i64> {
        self.causes.iter().find_map(|c| match c {
            Cause::Exit(c) => Some(*c),
            Cause::Signal(_) => Some(-1),
            _ => None,
        })
    }
    pub fn is_cancelled(&self) -> bool {
        self.causes.iter().any(|c| matches!(c, Cause::Cancelled))
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&GoString::from(self.bytes.clone()).text())
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self.causes.first()? {
            Cause::Store(e) => Some(e),
            Cause::History(e) => Some(e),
            Cause::Io(e) => Some(e),
            _ => None,
        }
    }
}
pub struct ExecOptions<'a> {
    pub dir: PathBuf,
    pub command: OsString,
    pub stdout: Option<Output>,
    pub stderr: Option<Output>,
    /// None inherits the native stdin handle; provided readers are cancelled
    /// by dropping their copy future, without a detached blocking IO thread.
    pub stdin: Option<&'a mut (dyn AsyncRead + Unpin + Send)>,
    pub extra_env: BTreeMap<OsString, OsString>,
    pub history: Option<&'a Log>,
    pub trigger: GoString,
    pub retention: Retention,
    pub max_output_bytes: i64,
    pub warnings: Vec<GoString>,
    pub on_start: Option<&'a mut (dyn FnMut(&GoString) + Send)>,
    pub grace: Duration,
}
impl ExecOptions<'_> {
    pub fn new(dir: impl Into<PathBuf>, command: impl Into<OsString>) -> Self {
        Self {
            dir: dir.into(),
            command: command.into(),
            stdout: None,
            stderr: None,
            stdin: None,
            extra_env: BTreeMap::new(),
            history: None,
            trigger: GoString::default(),
            retention: Retention::default(),
            max_output_bytes: 0,
            warnings: vec![],
            on_start: None,
            grace: DEFAULT_GRACE,
        }
    }
}
pub struct Runner<'a> {
    store: &'a Store,
}
struct Prepared {
    command: Command,
    shell: OsString,
}
impl<'a> Runner<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self { store }
    }
    fn prepare(&self, dir: &Path, opts: &ExecOptions<'_>) -> Result<Prepared, Error> {
        let inspected = self.store.inspect(dir).map_err(|e| {
            Error::new(e.error_bytes(), Cause::Store(e)).context(
                [
                    b"checking authorization for ",
                    bytes(dir.as_os_str()).as_slice(),
                ]
                .concat(),
            )
        })?;
        let raw_dir = bytes(dir.as_os_str());
        let d = raw_dir.as_slice();
        let message = match inspected.status {
            DirStatus::Allowed => None,
            DirStatus::Unauthorized => Some(
                [
                    b"directory ",
                    d,
                    b" is unauthorized: run 'cron-person allow ",
                    d,
                    b"' to authorize",
                ]
                .concat(),
            ),
            DirStatus::Changed => Some(
                [
                    b"directory ",
                    d,
                    b" has changed .cronrc (hash mismatch / blocked): run 'cron-person allow ",
                    d,
                    b"' to approve changes",
                ]
                .concat(),
            ),
            DirStatus::MissingCronrc => Some([b"no .cronrc file found in ", d].concat()),
            DirStatus::Orphan => {
                Some([b"directory ", d, b" or its .cronrc does not exist on disk"].concat())
            }
            other => Some(
                [
                    b"directory ",
                    d,
                    b" has invalid status: ",
                    other.as_str().as_bytes(),
                ]
                .concat(),
            ),
        };
        if let Some(m) = message {
            return Err(Error::message(m));
        }
        self.command_from_snapshot(dir, opts, inspected.snapshot.as_deref().unwrap_or_default())
    }
    fn command_from_snapshot(
        &self,
        dir: &Path,
        opts: &ExecOptions<'_>,
        snapshot: &[u8],
    ) -> Result<Prepared, Error> {
        let path = dir.join(".cronrc");
        let parsed = native::parse(snapshot, &path).map_err(|e| {
            Error::message(e.into_bytes())
                .context([b"parsing ", bytes(path.as_os_str()).as_slice()].concat())
        })?;
        let mut shell = std::env::var_os("SHELL")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        if let Some(s) = parsed.env.get("SHELL").filter(|s| !s.is_empty()) {
            shell = os(s);
        }
        let mut env: BTreeMap<_, _> = std::env::vars_os().collect();
        for (k, v) in parsed.env {
            env.insert(k.into(), os(&v));
        }
        env.extend(opts.extra_env.clone());
        env.insert("PWD".into(), dir.as_os_str().into());
        env.insert("CRON_PERSON_DIR".into(), dir.as_os_str().into());
        env.insert("CRON_PERSON_CRONRC".into(), path.into_os_string());
        let mut cmd = Command::new(&shell);
        cmd.arg("-c")
            .arg(&opts.command)
            .current_dir(dir)
            .env_clear()
            .envs(env)
            .kill_on_drop(true);
        Ok(Prepared {
            command: cmd,
            shell,
        })
    }
    pub async fn exec(&self, ctx: &Context, mut opts: ExecOptions<'_>) -> Result<(), Error> {
        let dir = store::absolute(&opts.dir).map_err(|e| {
            Error::new(e.error_bytes(), Cause::Store(e)).context(format!(
                "resolving target directory {}",
                native::quote(&bytes(opts.dir.as_os_str()))
            ))
        })?;
        let mut history_error = None;
        let rec = if let Some(log) = opts.history {
            match log.start(StartOptions {
                dir: bytes(dir.as_os_str()).into(),
                command: bytes(&opts.command).into(),
                trigger: opts.trigger.clone(),
                max_output_bytes: opts.max_output_bytes,
                warnings: opts.warnings.clone(),
            }) {
                Ok(rec) => {
                    if let Some(f) = &mut opts.on_start {
                        f(rec.id());
                    }
                    Some(rec)
                }
                Err(e) => {
                    history_error = Some(history_error_at(e, b"recording run"));
                    None
                }
            }
        } else {
            None
        };
        let mut cmd = match self.prepare(&dir, &opts) {
            Ok(cmd) => cmd,
            Err(e) => {
                if let Some(rec) = &rec {
                    history_error = rec.reject(e.bytes.clone()).err().map(history_error_plain);
                }
                return Error::join(Some(e).into_iter().chain(history_error).chain(prune(&opts)));
            }
        };
        let grace = if opts.grace.is_zero() {
            DEFAULT_GRACE
        } else {
            opts.grace
        };
        let mut run_error = run_group(ctx, &mut cmd, &mut opts, rec.as_ref(), grace)
            .await
            .err()
            .map(|e| e.context([b"task failed in ", bytes(dir.as_os_str()).as_slice()].concat()));
        if let Some(rec) = &rec {
            let task_error = run_error.as_ref().map(|e| TaskError {
                message: e.bytes.clone().into(),
                exit_code: e.exit_code().filter(|c| *c >= 0),
            });
            history_error = rec
                .finish(task_error.as_ref())
                .err()
                .map(history_error_plain);
        }
        Error::join(
            run_error
                .take()
                .into_iter()
                .chain(history_error)
                .chain(prune(&opts)),
        )
    }
}
fn history_error_plain(e: history::Error) -> Error {
    Error::new(e.error_bytes().to_vec(), Cause::History(e))
}
fn history_error_at(e: history::Error, prefix: &[u8]) -> Error {
    history_error_plain(e).context(prefix)
}
fn prune(opts: &ExecOptions<'_>) -> Option<Error> {
    opts.history
        .and_then(|l| l.prune(opts.retention, history::Time::now()).err())
        .map(|e| history_error_at(e, b"pruning run history"))
}
pub(crate) fn io_error(e: io::Error) -> Error {
    let b = match e.raw_os_error() {
        Some(code) => filelock::Error::Os(io::Error::from_raw_os_error(code)).error_bytes(),
        None => e.to_string().into_bytes(),
    };
    Error::new(b, Cause::Io(e))
}
pub(crate) fn bytes(s: &OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        s.as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        s.to_string_lossy().as_bytes().to_vec()
    }
}
pub(crate) fn os(b: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(b.to_vec())
    }
    #[cfg(windows)]
    {
        GoString::from(b.to_vec()).text().into()
    }
}
pub(crate) fn allow_relative_shell() -> bool {
    std::env::var("GODEBUG")
        .unwrap_or_default()
        .split(',')
        .rev()
        .find_map(|s| s.strip_prefix("execerrdot="))
        .is_some_and(|s| s == "0")
}
fn resolve_shell(shell: &OsStr, _dir: &Path) -> Result<OsString, Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !bytes(shell).contains(&b'/') {
            for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
                let path = dir.join(shell);
                if path.metadata().is_ok_and(|m| {
                    if m.is_dir() {
                        return false;
                    }
                    let Ok(path) = std::ffi::CString::new(bytes(path.as_os_str())) else {
                        return false;
                    };
                    // SAFETY: a live NUL-terminated path, with scalar flags.
                    if unsafe {
                        libc::faccessat(libc::AT_FDCWD, path.as_ptr(), libc::X_OK, libc::AT_EACCESS)
                    } == 0
                    {
                        return true;
                    }
                    match io::Error::last_os_error().raw_os_error() {
                        Some(libc::ENOSYS | libc::EPERM) => m.permissions().mode() & 0o111 != 0,
                        _ => false,
                    }
                }) {
                    if !path.is_absolute() && !allow_relative_shell() {
                        return Err(Error::message(format!("exec: {}: cannot run executable found relative to current directory",native::quote(&bytes(shell))).into_bytes()));
                    }
                    return Ok(path.into_os_string());
                }
            }
            return Err(Error::message(
                format!(
                    "exec: {}: executable file not found in $PATH",
                    native::quote(&bytes(shell))
                )
                .into_bytes(),
            ));
        }
    }
    #[cfg(windows)]
    return crate::windows_shell::resolve(shell, _dir);
    #[cfg(unix)]
    Ok(shell.into())
}
async fn pump(
    mut read: impl AsyncRead + Unpin,
    mut record: Option<history::StreamWriter>,
    output: Option<Output>,
    stderr: bool,
) -> Result<(), Error> {
    let mut broken = false;
    let mut buf = [0; 32768];
    loop {
        let n = read.read(&mut buf).await.map_err(io_error)?;
        if n == 0 {
            return Ok(());
        }
        if let Some(r) = &mut record {
            r.write_all(&buf[..n]).map_err(io_error)?;
        }
        if broken {
            continue;
        }
        let result = match &output {
            Some(w) => w
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .write_all(&buf[..n]),
            None => {
                if stderr {
                    let mut stream = io::stderr().lock();
                    stream.write_all(&buf[..n]).and_then(|()| stream.flush())
                } else {
                    // Stdout is line-buffered; live tasks may emit prompts
                    // without a newline before waiting for the caller's input.
                    let mut stream = io::stdout().lock();
                    stream.write_all(&buf[..n]).and_then(|()| stream.flush())
                }
            }
        };
        if let Err(e) = result {
            if record.is_some() {
                broken = true;
            } else {
                return Err(io_error(e));
            }
        }
    }
}
async fn run_group(
    ctx: &Context,
    prepared: &mut Prepared,
    opts: &mut ExecOptions<'_>,
    rec: Option<&Recording>,
    grace: Duration,
) -> Result<(), Error> {
    // std::process replaces a NUL-bearing program with a diagnostic placeholder.
    // Keep the actual shell bytes for lookup and Go's validation precedence.
    let resolved = resolve_shell(&prepared.shell, &opts.dir)?;
    let cmd = &mut prepared.command;
    let old = cmd.as_std();
    let mut resolved_cmd = Command::new(resolved);
    resolved_cmd
        .args(old.get_args())
        .env_clear()
        .envs(old.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .kill_on_drop(true);
    if let Some(dir) = old.get_current_dir() {
        resolved_cmd.current_dir(dir);
    }
    *cmd = resolved_cmd;
    if ctx.is_cancelled() {
        return Err(Error::new(b"context canceled".to_vec(), Cause::Cancelled));
    }
    if cmd
        .as_std()
        .get_envs()
        .any(|(key, value)| bytes(key).contains(&0) || value.is_some_and(|v| bytes(v).contains(&0)))
    {
        return Err(Error::message(
            b"exec: environment variable contains NUL".to_vec(),
        ));
    }
    if bytes(&opts.command).contains(&0) {
        return Err(io_error(io::Error::from_raw_os_error(if cfg!(windows) {
            (1 << 29) + 39
        } else {
            22
        }))
        .context([b"fork/exec ", bytes(cmd.as_std().get_program()).as_slice()].concat()));
    }
    Group::prepare(cmd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if opts.stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::inherit()
    });
    let mut child = cmd.spawn().map_err(|e| {
        io_error(e).context([b"fork/exec ", bytes(cmd.as_std().get_program()).as_slice()].concat())
    })?;
    let mut group = match Group::attach(&child) {
        Ok(g) => g,
        Err(e) => {
            let kill = child.kill().await.err().map(io_error);
            return Error::join(
                Some(e.context(b"tracking task processes"))
                    .into_iter()
                    .chain(kill),
            );
        }
    };
    // Every pipe is moved into this future. Dropping it at the drain deadline
    // closes descriptors rather than leaving reader threads behind.
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin = child.stdin.take();
    let input = opts.stdin.take();
    let copies = async {
        let out = async {
            if let Some(p) = stdout {
                pump(p, rec.map(Recording::stdout), opts.stdout.clone(), false).await
            } else {
                Ok(())
            }
        };
        let err = async {
            if let Some(p) = stderr {
                pump(p, rec.map(Recording::stderr), opts.stderr.clone(), true).await
            } else {
                Ok(())
            }
        };
        let input = async {
            if let (Some(mut w), Some(r)) = (stdin, input) {
                if let Err(e) = tokio::io::copy(r, &mut w).await {
                    // os/exec ignores a closed child's stdin pipe, while
                    // preserving errors supplied by the input reader.
                    if !matches!(e.raw_os_error(), Some(32)) && !cfg!(windows) {
                        return Err(io_error(e));
                    }
                    #[cfg(windows)]
                    if !matches!(e.raw_os_error(), Some(232 | 233)) {
                        return Err(io_error(e));
                    }
                }
                // Closing the pipe is a resource operation, not another write.
                drop(w);
            }
            Ok::<_, Error>(())
        };
        tokio::pin!(out, err, input);
        let mut pending = [true; 3];
        let mut error = None;
        while pending.iter().any(|p| *p) {
            let (index, result) = tokio::select! {
                r=&mut out,if pending[0] => (0,r),
                r=&mut err,if pending[1] => (1,r),
                r=&mut input,if pending[2] => (2,r),
            };
            pending[index] = false;
            if error.is_none() {
                error = result.err();
            }
        }
        Error::join(error)
    };
    tokio::pin!(copies);
    let mut copy_result = None;
    let mut status = None;
    let mut cancelled = false;
    let mut kill_at = None;
    let mut drain_at = None;
    let mut drain_expired = false;
    loop {
        // A shell can exit on TERM while a redirected descendant ignores it.
        // Complete scheduled escalation before releasing group ownership.
        if status.is_some() && copy_result.is_some() && kill_at.is_none() {
            break;
        }
        tokio::select! {
            s=child.wait(),if status.is_none()=>{status=Some(s);drain_at=Some(Instant::now()+grace);},
            r=&mut copies,if copy_result.is_none()=>{copy_result=Some(r);},
            ()=ctx.cancelled(),if !cancelled&&status.is_none()=>{ cancelled=true;kill_at=Some(Instant::now()+grace);let _=group.terminate(); },
            ()=sleep_until(kill_at),if kill_at.is_some()=>{let _=group.kill();kill_at=None;},
            ()=sleep_until(drain_at),if drain_at.is_some()&&copy_result.is_none()=>{
                drain_expired = true;
                copy_result=Some(Ok(()));
            },
        }
    }
    let close = group.close().err();
    let status = match status {
        Some(s) => s.map_err(io_error),
        None => return Error::join(close),
    }?;
    let error = if status.success() {
        cancelled.then(|| Error::new(b"context canceled".to_vec(), Cause::Cancelled))
    } else {
        Some(status_error(status))
    };
    if drain_expired
        && error.is_none()
        && let Some(rec) = rec
    {
        rec.warn(format!("output stayed open {} after the task exited, so capture stopped; redirect the output of background processes",duration_text(grace)));
    }
    let error = error.or_else(|| copy_result.and_then(Result::err));
    Error::join(error.into_iter().chain(close))
}
async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(d) => time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}
fn duration_text(d: Duration) -> String {
    if d.as_nanos().is_multiple_of(1_000_000_000) {
        format!("{}s", d.as_secs())
    } else if d.as_nanos().is_multiple_of(1_000_000) {
        format!("{}ms", d.as_millis())
    } else {
        format!("{}s", d.as_secs_f64())
    }
}
fn status_error(s: std::process::ExitStatus) -> Error {
    if let Some(code) = s.code() {
        let code = if cfg!(windows) {
            i64::from(code as u32)
        } else {
            i64::from(code)
        };
        let text = if cfg!(windows) && code >= 1 << 16 {
            format!("exit status {code:#x}")
        } else {
            format!("exit status {code}")
        };
        return Error::new(text.into_bytes(), Cause::Exit(code));
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let signal = s.signal().unwrap_or_default();
        // Go syscall's platform names are independent of locale and libc's
        // shared strsignal buffer. Other signals retain the numeric fallback.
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
        let name = names
            .get(signal as usize)
            .filter(|n| !n.is_empty())
            .map_or_else(|| format!("signal {signal}"), |n| (*n).to_owned());
        let core = if s.core_dumped() {
            " (core dumped)"
        } else {
            ""
        };
        Error::new(
            format!("signal: {name}{core}").into_bytes(),
            Cause::Signal(signal),
        )
    }
    #[cfg(windows)]
    {
        Error::message(b"process exited without a status".to_vec())
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/support/snapshot.rs"]
mod tests;
