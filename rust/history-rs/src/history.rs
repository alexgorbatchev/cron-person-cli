//! Filesystem-backed run history with OS-held recorder liveness.
use crate::{metadata, paths, platform};
use chrono::{NaiveDateTime, TimeZone, Utc};
use filelock_rs::filelock;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub use crate::recording::{Recording, StartOptions, StreamWriter, TaskError};
pub use crate::time::Time;
pub const TRIGGER_CRON: &str = "cron";
pub const TRIGGER_MANUAL: &str = "manual";
pub const STATUS_RUNNING: &str = "running";
pub const STATUS_SUCCEEDED: &str = "succeeded";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_BLOCKED: &str = "blocked";
pub const STATUS_INTERRUPTED: &str = "interrupted";
pub const MAX_PARTIAL_LINE: usize = 65536;
pub(crate) const META: &str = "meta.json";
pub(crate) const TASK: &str = "task.json";
pub(crate) const OUTPUT: &str = "output.log";
pub(crate) const LOCK: &str = "run.lock";

/// A Go string is a byte sequence. JSON persistence replaces invalid UTF-8,
/// while task identity and capture retain every original byte.
#[derive(Clone, Default, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoString(pub Vec<u8>);
impl GoString {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn text(&self) -> String {
        let mut out = String::new();
        for part in self.0.utf8_chunks() {
            out.push_str(part.valid());
            for _ in part.invalid() {
                out.push('\u{fffd}');
            }
        }
        out
    }
}
impl From<&str> for GoString {
    fn from(s: &str) -> Self {
        Self(s.as_bytes().to_vec())
    }
}
impl From<String> for GoString {
    fn from(s: String) -> Self {
        Self(s.into_bytes())
    }
}
impl From<Vec<u8>> for GoString {
    fn from(s: Vec<u8>) -> Self {
        Self(s)
    }
}
impl fmt::Display for GoString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}
pub type Trigger = GoString;
pub type Status = GoString;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Error {
    pub(crate) bytes: Vec<u8>,
    pub(crate) missing: bool,
    pub(crate) exists: bool,
    pub(crate) not_found: bool,
    pub(crate) broken_pipe: bool,
}
impl Error {
    pub fn new(text: impl Into<GoString>) -> Self {
        Self {
            bytes: text.into().0,
            ..Self::default()
        }
    }
    pub fn error_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn is_not_found(&self) -> bool {
        self.not_found
    }
    pub fn is_missing(&self) -> bool {
        self.missing
    }
    pub fn is_broken_pipe(&self) -> bool {
        self.broken_pipe
    }
    pub(crate) fn context(mut self, prefix: impl AsRef<[u8]>) -> Self {
        self.bytes = [prefix.as_ref(), b": ", &self.bytes].concat();
        self
    }
    pub(crate) fn io(e: io::Error, op: &'static str, path: &Path) -> Self {
        // Go rejects embedded NUL before the OS call and reports EINVAL.
        let e = if platform::bytes(path).contains(&0) {
            io::Error::other("invalid argument")
        } else {
            e
        };
        Self {
            missing: e.kind() == io::ErrorKind::NotFound,
            exists: e.kind() == io::ErrorKind::AlreadyExists,
            broken_pipe: e.kind() == io::ErrorKind::BrokenPipe,
            ..Self::lock(filelock::Error::Os(e))
        }
        .context(platform::label(op.as_bytes(), path))
    }
    pub(crate) fn lock(e: filelock::Error) -> Self {
        Self::new(e.error_bytes())
    }
    pub(crate) fn from_io(e: io::Error) -> Self {
        if let Some(error) = e.get_ref().and_then(|e| e.downcast_ref::<Error>()) {
            return error.clone();
        }
        let broken_pipe = e.kind() == io::ErrorKind::BrokenPipe;
        Self {
            broken_pipe,
            ..Self::lock(filelock::Error::Os(e))
        }
    }
    pub(crate) fn join(errors: impl IntoIterator<Item = Self>) -> Option<Self> {
        errors.into_iter().reduce(|mut joined, error| {
            joined.bytes.push(b'\n');
            joined.bytes.extend(error.bytes);
            joined.missing |= error.missing;
            joined.exists |= error.exists;
            joined.not_found |= error.not_found;
            joined.broken_pipe |= error.broken_pipe;
            joined
        })
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&GoString(self.bytes.clone()).text())
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub id: GoString,
    pub task_id: GoString,
    pub dir: GoString,
    pub command: GoString,
    pub trigger: Trigger,
    pub status: Status,
    pub started_at: Time,
    pub finished_at: Time,
    pub exit_code: Option<i64>,
    pub error: GoString,
    pub warnings: Vec<GoString>,
    pub truncated: bool,
}
impl Run {
    pub fn duration(&self) -> i64 {
        if self.finished_at.is_zero() {
            0
        } else {
            self.finished_at.sub_nanos(&self.started_at)
        }
    }
    pub fn json(&self) -> Result<Vec<u8>> {
        metadata::encode_run(self)
    }
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        metadata::decode_run(bytes)
    }
}
pub fn task_id(dir: impl AsRef<[u8]>, command: impl AsRef<[u8]>) -> String {
    let mut digest = Sha256::new();
    digest.update(dir);
    digest.update([0]);
    digest.update(command);
    hex(&digest.finalize()[..6])
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn dir_for_store(path: impl AsRef<Path>) -> PathBuf {
    paths::dir_for_store(path.as_ref())
}
pub fn new(root: impl Into<PathBuf>) -> Log {
    Log::new(root)
}

#[derive(Clone, Debug)]
pub struct Log {
    root: PathBuf,
}
#[derive(Default, Clone, Debug)]
pub struct Filter {
    pub dir: GoString,
    pub task_id: GoString,
    pub limit: i64,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Retention {
    pub max_age: i64,
    pub max_bytes: i64,
}
#[derive(Clone, Debug)]
pub(crate) struct RunRef {
    pub task: GoString,
    pub id: GoString,
}
impl Log {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub(crate) fn run_dir(&self, r: &RunRef) -> PathBuf {
        paths::join(&[&self.root, &platform::path(&r.task), &platform::path(&r.id)])
    }
    pub fn output_path(&self, run: &Run) -> PathBuf {
        paths::join(&[
            &self.root,
            &platform::path(&run.task_id),
            &platform::path(&run.id),
            Path::new(OUTPUT),
        ])
    }
    fn scan(&self, filter: Option<&Filter>) -> Result<Vec<RunRef>> {
        let tasks = match platform::read_dir(&self.root) {
            Ok(x) => x,
            Err(e) if e.is_missing() => return Ok(Vec::new()),
            Err(e) => return Err(e.context(b"reading history")),
        };
        let mut refs = Vec::new();
        for (name, is_dir) in tasks {
            if !is_dir {
                continue;
            }
            if let Some(f) = filter {
                if !f.task_id.is_empty() && name != f.task_id {
                    continue;
                }
                if !f.dir.is_empty() {
                    let path = self.root.join(platform::path(&name)).join(TASK);
                    let bytes = platform::read_json(&path)?;
                    if metadata::decode_task(&bytes)
                        .map_err(|e| e.context(platform::label(b"parsing", &path)))?
                        .0
                        != f.dir
                    {
                        continue;
                    }
                }
            }
            let path = self.root.join(platform::path(&name));
            for (id, dir) in platform::read_dir(&path).map_err(|e| {
                e.context([b"reading task history ".as_slice(), name.as_bytes()].concat())
            })? {
                if dir && run_started(&id).is_some() {
                    refs.push(RunRef {
                        task: name.clone(),
                        id,
                    });
                }
            }
        }
        refs.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(refs)
    }
    pub fn list(&self, filter: &Filter) -> Result<Vec<Run>> {
        let mut refs = self.scan(Some(filter))?;
        refs.reverse();
        if filter.limit > 0 {
            refs.truncate(filter.limit as usize);
        }
        let mut runs = Vec::new();
        for r in refs {
            match self.read_run(&r) {
                Ok(run) => runs.push(run),
                Err(e) if e.is_missing() => (),
                Err(e) => return Err(e),
            }
        }
        Ok(runs)
    }
    pub fn get(&self, id: impl Into<GoString>) -> Result<Run> {
        let id = id.into();
        let absent = || Error {
            bytes: [b"run not found: ".as_slice(), id.as_bytes()].concat(),
            not_found: true,
            ..Error::default()
        };
        if run_started(&id).is_none() || !platform::safe_id(&id) {
            return Err(absent());
        }
        let tasks = match platform::read_dir(&self.root) {
            Ok(x) => x,
            Err(e) if e.is_missing() => Vec::new(),
            Err(e) => return Err(e.context(b"reading history")),
        };
        for (task, dir) in tasks {
            if dir {
                match self.read_run(&RunRef {
                    task,
                    id: id.clone(),
                }) {
                    Err(e) if e.is_missing() => continue,
                    result => return result,
                }
            }
        }
        Err(absent())
    }
    pub(crate) fn read_run(&self, r: &RunRef) -> Result<Run> {
        let mut run = self.read_meta(r)?;
        if run.status.as_bytes() != STATUS_RUNNING.as_bytes() || self.locked(r)? {
            return Ok(run);
        }
        run = self.read_meta(r)?;
        if run.status.as_bytes() == STATUS_RUNNING.as_bytes() {
            run.status = STATUS_INTERRUPTED.into();
        }
        Ok(run)
    }
    fn read_meta(&self, r: &RunRef) -> Result<Run> {
        let path = self.run_dir(r).join(META);
        metadata::decode_run(&platform::read_json(&path)?)
            .map_err(|e| e.context(platform::label(b"parsing", &path)))
    }
    pub(crate) fn locked(&self, r: &RunRef) -> Result<bool> {
        let path = self.run_dir(r).join(LOCK);
        let file = match platform::open(&path, platform::Open::Probe) {
            Ok(f) => f,
            Err(e) if e.is_missing() => return Ok(false),
            Err(e) => return Err(e.context(b"opening run lock")),
        };
        // A fresh open is essential: duplicates share Unix flock ownership.
        let lock = filelock::LockFile::from_file(file, path);
        match filelock::try_lock(&lock) {
            Ok(()) => Ok(false),
            Err(filelock::Error::Locked) => Ok(true),
            Err(e) => Err(Error::lock(e).context(b"probing run lock")),
        }
    }
    pub fn prune(&self, retention: Retention, now: Time) -> Result<()> {
        if retention.max_age <= 0 && retention.max_bytes <= 0 {
            return Ok(());
        }
        let refs = self.scan(None)?;
        let mut newest = HashMap::new();
        for r in &refs {
            newest.insert(r.task.clone(), r.id.clone());
        }
        let mut total = 0i64;
        let mut candidates = Vec::new();
        for r in refs {
            let path = self.run_dir(&r);
            let size = match platform::dir_size(&path) {
                Ok(n) => n,
                Err(e) if e.is_missing() => continue,
                Err(e) => return Err(e),
            };
            total = total.wrapping_add(size);
            if newest.get(&r.task) == Some(&r.id) {
                continue;
            }
            let creating = || {
                path.join(META).metadata().is_err()
                    && now.sub_nanos(&run_started(&r.id).unwrap()) < 60_000_000_000
            };
            if !self.locked(&r)? && !creating() {
                candidates.push((r, size));
            }
        }
        let mut errors = Vec::new();
        let mut kept = Vec::new();
        let mut remove = |(r, size): &(RunRef, i64)| match platform::remove_all(&self.run_dir(r)) {
            Ok(()) => *size,
            Err(e) => {
                errors.push(e.context([b"pruning run ".as_slice(), r.id.as_bytes()].concat()));
                0
            }
        };
        for c in candidates {
            if retention.max_age > 0
                && now.sub_nanos(&run_started(&c.0.id).unwrap()) > retention.max_age
            {
                total = total.wrapping_sub(remove(&c));
            } else {
                kept.push(c);
            }
        }
        for candidate in kept {
            if retention.max_bytes <= 0 || total <= retention.max_bytes {
                break;
            }
            total = total.wrapping_sub(remove(&candidate));
        }
        Error::join(errors).map_or(Ok(()), Err)
    }
    pub fn write_output(&self, writer: &mut impl Write, run: &Run, tail: i64) -> Result<()> {
        let mut file = platform::read_output(&self.output_path(run))
            .map_err(|e| e.context(b"opening run output"))?;
        write_tail(&mut file, writer, tail)
    }
    pub fn follow(
        &self,
        context: &Context,
        writer: &mut impl Write,
        run: &Run,
        tail: i64,
        interval: Duration,
    ) -> Result<Run> {
        self.follow_with(context, run, interval, |file, first| {
            write_tail(file, writer, if first { tail } else { 0 })
        })
    }
    /// Follow into an actual file descriptor, retaining native copy failures.
    pub fn follow_file(
        &self,
        context: &Context,
        writer: std::fs::File,
        writer_path: &Path,
        run: &Run,
        tail: i64,
        interval: Duration,
    ) -> Result<Run> {
        let mut writer = platform::FileStream::new(writer, writer_path);
        self.follow_with(context, run, interval, |file, first| {
            if first && tail > 0 {
                write_tail(file, &mut writer, tail)
            } else {
                writer.copy_from(file)
            }
        })
    }
    fn follow_with(
        &self,
        context: &Context,
        run: &Run,
        interval: Duration,
        mut copy: impl FnMut(&mut platform::FileStream, bool) -> Result<()>,
    ) -> Result<Run> {
        let mut file = platform::read_output(&self.output_path(run))
            .map_err(|e| e.context(b"opening run output"))?;
        copy(&mut file, true)?;
        let reference = RunRef {
            task: run.task_id.clone(),
            id: run.id.clone(),
        };
        loop {
            let live = self.locked(&reference)?;
            copy(&mut file, false)?;
            if !live {
                return self.read_run(&reference);
            }
            context.wait(interval)?;
        }
    }
}

pub(crate) fn run_started(id: &GoString) -> Option<Time> {
    let dash = id.0.iter().position(|b| *b == b'-')?;
    let prefix = std::str::from_utf8(&id.0[..dash]).ok()?;
    if prefix.len() != 23
        || !matches!(prefix.as_bytes()[15], b'.' | b',')
        || prefix.as_bytes()[22] != b'Z'
    {
        return None;
    }
    NaiveDateTime::parse_from_str(&prefix.replace(',', "."), "%Y%m%dT%H%M%S%.6fZ")
        .ok()
        .filter(|n| n.and_utc().timestamp_subsec_nanos() < 1_000_000_000)
        .map(|n| Time::from_datetime(Utc.from_utc_datetime(&n)))
}
pub(crate) fn new_run_id(now: &Time) -> Result<GoString> {
    let mut random = [0u8; 4];
    getrandom::fill(&mut random)
        .map_err(|e| Error::new(e.to_string()).context(b"generating run id"))?;
    Ok(format!(
        "{}-{}",
        now.utc().format("%Y%m%dT%H%M%S%.6fZ"),
        hex(&random)
    )
    .into())
}
pub(crate) fn write_tail(reader: &mut impl Read, writer: &mut impl Write, tail: i64) -> Result<()> {
    if tail <= 0 {
        return copy_output(reader, writer);
    }
    let mut lines = VecDeque::new();
    let mut buf = Vec::new();
    let mut push = |buf: &mut Vec<u8>| {
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        lines.push_back(std::mem::take(buf));
        if lines.len() as i64 > tail {
            lines.pop_front();
        }
    };
    let mut input = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut input)
            .map_err(|e| Error::from_io(e).context(b"reading run output"))?;
        if n == 0 {
            if !buf.is_empty() {
                push(&mut buf);
            }
            break;
        }
        for &b in &input[..n] {
            if b == b'\n' {
                push(&mut buf);
            } else {
                buf.push(b);
            }
            if buf.len() >= MAX_PARTIAL_LINE + 8 {
                return Err(Error::new(
                    "reading run output: bufio.Scanner: token too long",
                ));
            }
        }
    }
    for line in lines {
        // fmt.Fprintln makes one Write and returns its error, without checking
        // a writer that violates Go's short-write contract by returning nil.
        writer
            .write(&[line.as_slice(), b"\n"].concat())
            .map_err(Error::from_io)?;
    }
    Ok(())
}

pub(crate) fn copy_output(reader: &mut impl Read, writer: &mut impl Write) -> Result<()> {
    let result = || -> Result<()> {
        let mut buffer = [0; 32768];
        loop {
            let n = reader.read(&mut buffer).map_err(Error::from_io)?;
            if n == 0 {
                return Ok(());
            }
            let written = writer.write(&buffer[..n]).map_err(Error::from_io)?;
            if written > n {
                return Err(Error::new("invalid write result"));
            }
            if written < n {
                return Err(Error::new("short write"));
            }
        }
    }();
    result.map_err(|e| e.context(b"reading run output"))
}

/// Cancellation wakes a follower immediately; deadlines share the same wait.
#[derive(Clone, Debug, Default)]
pub struct Context {
    state: Arc<(Mutex<bool>, Condvar)>,
    deadline: Option<Instant>,
}
impl Context {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_deadline(deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            ..Self::default()
        }
    }
    pub fn cancel(&self) {
        let (lock, cv) = &*self.state;
        *lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        cv.notify_all();
    }
    fn wait(&self, interval: Duration) -> Result<()> {
        let (lock, cv) = &*self.state;
        let guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let check = |c: bool| {
            if c {
                Err(Error::new("context canceled"))
            } else if self.deadline.is_some_and(|d| Instant::now() >= d) {
                Err(Error::new("context deadline exceeded"))
            } else {
                Ok(())
            }
        };
        check(*guard)?;
        let duration = self
            .deadline
            .map(|d| interval.min(d.saturating_duration_since(Instant::now())))
            .unwrap_or(interval);
        let (guard, _) = cv
            .wait_timeout_while(guard, duration, |cancelled| !*cancelled)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        check(*guard)
    }
}
