//! Native authorization transactions and snapshot inspection.
//!
//! Authorization JSON and timestamp decoding use the approved Rust library
//! semantics. Approval still hashes and executes the exact validated snapshot.
use chrono::{DateTime, FixedOffset, Timelike, Utc};
use cronrc_rs::port::native::{self as cronrc, CronFile};
use filelock_rs::filelock::{self, LockFile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, error,
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(filelock::Error),
    Lock(filelock::ReleaseError),
    Cronrc(cronrc::ParseFileError),
    Message(String),
    Bytes(Vec<u8>),
    Context(Vec<u8>, Box<Error>),
}
impl Error {
    fn context(self, context: impl AsRef<[u8]>) -> Self {
        Self::Context(context.as_ref().to_vec(), Box::new(self))
    }
    fn at(self, prefix: &str, path: &Path) -> Self {
        self.context([prefix.as_bytes(), &path_bytes(path)].concat())
    }
    pub fn error_bytes(&self) -> Vec<u8> {
        match self {
            Self::Io(e) => e.error_bytes(),
            Self::Lock(e) => e.error_bytes(),
            Self::Cronrc(e) => e.error_bytes(),
            Self::Message(s) => s.as_bytes().to_vec(),
            Self::Bytes(bytes) => bytes.clone(),
            Self::Context(c, e) => [c.as_slice(), b": ", &e.error_bytes()].concat(),
        }
    }
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Io(e) => e.raw_os_error(),
            Self::Lock(e) => e.0.iter().find_map(filelock::Error::raw_os_error),
            Self::Cronrc(e) => e.raw_os_error(),
            Self::Context(_, e) => e.raw_os_error(),
            Self::Message(_) | Self::Bytes(_) => None,
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.error_bytes()))
    }
}
impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Lock(e) => Some(e),
            Self::Cronrc(e) => Some(e),
            Self::Context(_, e) => Some(e),
            Self::Message(_) | Self::Bytes(_) => None,
        }
    }
}
fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        path.as_os_str().as_encoded_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}
pub(crate) fn io_at(op: &'static str, path: &Path, e: io::Error) -> Error {
    Error::Io(filelock::Error::Path {
        operation: op,
        path: path.into(),
        error: Box::new(filelock::Error::Os(e)),
    })
}

/// Lexical absolute identity; never resolve symlinks or require existence.
pub fn absolute(path: &Path) -> Result<PathBuf> {
    cronrc_rs::port::raw::absolute(path).map_err(|e| {
        let error = Error::Io(filelock::Error::Os(e));
        if cfg!(windows) {
            error
        } else {
            error.context("getwd")
        }
    })
}
pub fn default_store_path() -> Result<PathBuf> {
    let state = env::var_os("XDG_STATE_HOME").unwrap_or_default();
    if Path::new(&state).is_absolute() {
        return absolute(
            &PathBuf::from(state)
                .join("cron-person")
                .join("allowed.json"),
        );
    }
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = env::var_os(variable)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            let missing = if cfg!(windows) {
                "%userprofile%"
            } else {
                "$HOME"
            };
            Error::Message(format!(
                "resolving user home directory: {missing} is not defined"
            ))
        })?;
    // HOME may be relative. Go joins and cleans it without making it absolute.
    let path = PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("cron-person")
        .join("allowed.json");
    if path.is_absolute() {
        absolute(&path)
    } else {
        let mut clean = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => (),
                Component::ParentDir
                    if matches!(clean.components().next_back(), Some(Component::Normal(_))) =>
                {
                    clean.pop();
                }
                _ => clean.push(part.as_os_str()),
            }
        }
        Ok(clean)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Time(String);
impl Default for Time {
    fn default() -> Self {
        Self("0001-01-01T00:00:00Z".into())
    }
}
impl Time {
    pub fn parse(value: &str) -> Result<Self> {
        let time =
            DateTime::parse_from_rfc3339(value).map_err(|e| Error::Message(e.to_string()))?;
        Ok(Self::from_datetime(time))
    }
    fn from_datetime(time: DateTime<FixedOffset>) -> Self {
        let mut text = time.format("%Y-%m-%dT%H:%M:%S").to_string();
        if time.nanosecond() != 0 {
            text.push('.');
            text.push_str(format!("{:09}", time.nanosecond()).trim_end_matches('0'));
        }
        if time.offset().local_minus_utc() == 0 {
            text.push('Z');
        } else {
            text.push_str(&time.format("%:z").to_string());
        }
        Self(text)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    fn now() -> Self {
        let time: DateTime<Utc> = std::time::SystemTime::now().into();
        Self::from_datetime(time.fixed_offset())
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Record {
    pub dir: PathBuf,
    pub path: PathBuf,
    pub hash: String,
    pub allowed_at: Time,
}
impl<'de> Deserialize<'de> for Record {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> std::result::Result<Self, D::Error> {
        struct RecordVisitor;
        impl<'de> serde::de::Visitor<'de> for RecordVisitor {
            type Value = Record;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an authorization record or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Record, E> {
                Ok(Record::default())
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Record, M::Error> {
                let mut record = Record::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.to_ascii_lowercase().as_str() {
                        "dir" => {
                            if let Some(v) = map.next_value::<Option<String>>()? {
                                record.dir = v.into();
                            }
                        }
                        "path" => {
                            if let Some(v) = map.next_value::<Option<String>>()? {
                                record.path = v.into();
                            }
                        }
                        "hash" => {
                            if let Some(v) = map.next_value::<Option<String>>()? {
                                record.hash = v;
                            }
                        }
                        "allowed_at" => {
                            if let Some(v) = map.next_value::<Option<String>>()? {
                                record.allowed_at =
                                    Time::parse(&v).map_err(serde::de::Error::custom)?;
                            }
                        }
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(record)
            }
        }
        decoder.deserialize_any(RecordVisitor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DirStatus {
    Allowed,
    Changed,
    Unauthorized,
    MissingCronrc,
    Orphan,
    Unreadable,
    Invalid,
}
#[derive(Debug)]
pub struct Inspection {
    pub record: Record,
    pub status: Option<DirStatus>,
    pub snapshot: Option<Vec<u8>>,
    pub error: Option<Error>,
}
#[derive(Debug)]
pub struct Inspected {
    pub status: DirStatus,
    pub record: Option<Record>,
    pub snapshot: Option<Vec<u8>>,
}
#[derive(Debug)]
pub struct Directory {
    pub record: Record,
    pub file: CronFile,
}
#[derive(Debug)]
pub struct Skipped {
    pub record: Record,
    pub status: DirStatus,
    pub problem: Error,
}
impl Inspection {
    fn assess(self) -> std::result::Result<Self, Box<Skipped>> {
        let problem = if let Ok(abs) = absolute(&self.record.dir)
            && abs.as_os_str() != self.record.dir.as_os_str()
        {
            Some((
                DirStatus::Unauthorized,
                Error::Bytes(
                    [
                        format!(
                            "store entry {} is not the canonical path ",
                            cronrc::quote(self.record.dir.as_os_str().as_encoded_bytes())
                        )
                        .as_bytes(),
                        &path_bytes(&abs),
                        b": run 'cron-person deny ",
                        &path_bytes(&abs),
                        b"' to remove it, then allow the directory again",
                    ]
                    .concat(),
                ),
            ))
        } else if unschedulable(&self.record.dir) {
            Some((DirStatus::Invalid, Error::Message("directory path contains a line break or NUL, which a crontab entry cannot hold".into())))
        } else if let Some(error) = self.error {
            return Err(Box::new(Skipped {
                record: self.record,
                status: DirStatus::Unreadable,
                problem: error,
            }));
        } else {
            match self.status {
                Some(DirStatus::Allowed) => None,
                Some(DirStatus::Changed) => Some((
                    DirStatus::Changed,
                    Error::Bytes(
                        [
                            b".cronrc changed since it was allowed: run 'cron-person allow "
                                .as_slice(),
                            &path_bytes(&self.record.dir),
                            b"' to approve it",
                        ]
                        .concat(),
                    ),
                )),
                Some(DirStatus::Orphan) => Some((
                    DirStatus::Orphan,
                    Error::Message(".cronrc no longer exists".into()),
                )),
                Some(DirStatus::MissingCronrc) => Some((
                    DirStatus::MissingCronrc,
                    Error::Message(".cronrc is not a regular file".into()),
                )),
                status => Some((
                    status.unwrap_or(DirStatus::Unauthorized),
                    Error::Message(format!(
                        "directory is {}",
                        status.map_or("", DirStatus::as_str)
                    )),
                )),
            }
        };
        match problem {
            Some((status, problem)) => Err(Box::new(Skipped {
                record: self.record,
                status,
                problem,
            })),
            None => Ok(self),
        }
    }
}
impl DirStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Changed => "changed",
            Self::Unauthorized => "unauthorized",
            Self::MissingCronrc => "missing_cronrc",
            Self::Orphan => "orphan",
            Self::Unreadable => "unreadable",
            Self::Invalid => "invalid",
        }
    }
}
fn unschedulable(path: &Path) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .any(|b| matches!(b, b'\r' | b'\n' | 0))
}
// Persisted keys are byte identities; Path equality would erase `./` and `/`.
type Records = BTreeMap<OsString, Record>;
pub struct Store {
    file_path: PathBuf,
    records: Mutex<Records>,
}
impl Store {
    pub fn new(file_path: impl AsRef<Path>) -> Result<Self> {
        let path = absolute(file_path.as_ref())
            .map_err(|e| e.at("resolving store path ", file_path.as_ref()))?;
        let records = match load(&path) {
            Ok(r) => r,
            Err(e)
                if e.raw_os_error() == Some(2) || cfg!(windows) && e.raw_os_error() == Some(3) =>
            {
                Records::new()
            }
            Err(e) => return Err(e.at("loading store from ", &path)),
        };
        Ok(Self {
            file_path: path,
            records: Mutex::new(records),
        })
    }
    pub fn path(&self) -> &Path {
        &self.file_path
    }
    fn guard(&self) -> Result<std::sync::MutexGuard<'_, Records>> {
        self.records
            .lock()
            .map_err(|_| Error::Message("store mutex poisoned".into()))
    }
    fn reload(&self, records: &mut Records) -> Result<()> {
        let result = fs::metadata(&self.file_path);
        match result {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                records.clear();
                return Ok(());
            }
            Err(e) => {
                // Go's Windows Stat resolves reparse points through CreateFile.
                let operation = if cfg!(windows) { "CreateFile" } else { "stat" };
                return Err(
                    io_at(operation, &self.file_path, e).at("loading store from ", &self.file_path)
                );
            }
            Ok(info) if info.is_dir() => return Ok(()),
            _ => (),
        }
        *records =
            load(&self.file_path).map_err(|e| e.at("loading store from ", &self.file_path))?;
        Ok(())
    }
    pub fn get(&self, dir: impl AsRef<Path>) -> Result<Option<Record>> {
        let mut records = self.guard()?;
        self.reload(&mut records)?;
        let dir = absolute(dir.as_ref()).map_err(|e| e.context("resolving directory path"))?;
        Ok(records.get(dir.as_os_str()).cloned())
    }
    pub fn list(&self) -> Result<Vec<Record>> {
        let mut records = self.guard()?;
        self.reload(&mut records)?;
        Ok(records.values().cloned().collect())
    }
    fn with_file_lock<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        create_dir_durably(parent(&self.file_path))
            .map_err(|e| e.context("creating state directory"))?;
        let mut lock_path = self.file_path.as_os_str().to_os_string();
        lock_path.push(".lock");
        let mut lock = filelock::lock_path(Path::new(&lock_path))
            .map_err(|e| Error::Lock(e).context("locking store file"))?;
        let result = action();
        let _ = lock.release(); // Go ignores release failures after the transaction.
        result
    }
    /// Validate and approve the raw .cronrc snapshot before committing under the store lock.
    pub fn allow(&self, dir: impl AsRef<Path>) -> Result<Record> {
        let mut records = self.guard()?;
        let dir = absolute(dir.as_ref()).map_err(|e| e.context("resolving directory path"))?;
        if unschedulable(&dir) {
            return Err(Error::Message(format!(
                "directory {} contains a line break or NUL, which a crontab entry cannot hold",
                cronrc::quote(dir.as_os_str().as_encoded_bytes())
            )));
        }
        let path = dir.join(".cronrc");
        let parsed = cronrc::parse_file(&path)
            .map_err(|e| Error::Cronrc(e).at("validating .cronrc in ", &dir))?;
        let record = Record {
            dir: dir.clone(),
            path,
            hash: parsed.hash,
            allowed_at: Time::now(),
        };
        self.with_file_lock(|| {
            self.reload(&mut records)?;
            let mut next = records.clone();
            next.insert(dir.into_os_string(), record.clone());
            self.save(&mut records, next)
        })?;
        Ok(record)
    }
    pub fn deny(&self, dir: impl AsRef<Path>) -> Result<()> {
        let mut records = self.guard()?;
        let dir = absolute(dir.as_ref()).map_err(|e| e.context("resolving directory path"))?;
        self.with_file_lock(|| {
            self.reload(&mut records)?;
            let mut next = records.clone();
            next.retain(|key, _| {
                key != dir.as_os_str() && !absolute(Path::new(key)).is_ok_and(|value| value == dir)
            });
            self.save(&mut records, next)
        })
    }
    fn save(&self, records: &mut Records, next: Records) -> Result<()> {
        let values: Vec<_> = next.values().collect();
        let mut data = serde_json::to_string_pretty(&values)
            .map_err(|e| Error::Message(e.to_string()).context("marshaling store data"))?;
        // encoding/json escapes HTML and JavaScript line/paragraph separators.
        for (from, to) in [
            ('<', "\\u003c"),
            ('>', "\\u003e"),
            ('&', "\\u0026"),
            ('\u{2028}', "\\u2028"),
            ('\u{2029}', "\\u2029"),
        ] {
            data = data.replace(from, to);
        }
        remove_stale(&self.file_path);
        let (mut file, tmp) =
            create_temp(&self.file_path).map_err(|e| e.context("writing store temp file"))?;
        let write = file
            .write_all(data.as_bytes())
            .map_err(|e| io_at("write", &tmp, e));
        let sync = sync_file(&file).map_err(|e| io_at("sync", &tmp, e));
        let close = close(file, &tmp);
        let failures: Vec<_> = [write, sync, close]
            .into_iter()
            .filter_map(|r| r.err())
            .collect();
        if !failures.is_empty() {
            let _ = fs::remove_file(&tmp);
            return Err(Error::Bytes(
                failures
                    .iter()
                    .map(Error::error_bytes)
                    .collect::<Vec<_>>()
                    .join(&b'\n'),
            )
            .context("writing store temp file"));
        }
        let renamed =
            if cfg!(unix) && fs::symlink_metadata(&self.file_path).is_ok_and(|m| m.is_dir()) {
                Err(io::Error::from_raw_os_error(17))
            } else {
                replace_store_file(&tmp, &self.file_path)
            };
        if let Err(e) = renamed {
            let _ = fs::remove_file(&tmp);
            return Err(Error::Bytes(
                [
                    b"rename ".as_slice(),
                    &path_bytes(&tmp),
                    b" ",
                    &path_bytes(&self.file_path),
                    b": ",
                    &filelock::Error::Os(e).error_bytes(),
                ]
                .concat(),
            )
            .context("committing store file"));
        }
        *records = next;
        sync_dir(parent(&self.file_path)).map_err(|e| e.context("flushing store directory"))
    }
    pub fn inspect(&self, dir: impl AsRef<Path>) -> Result<Inspected> {
        let dir = absolute(dir.as_ref()).map_err(|e| e.context("resolving path"))?;
        let data = read_snapshot(&dir.join(".cronrc"));
        let mut records = self.guard()?;
        self.reload(&mut records)?;
        let rec = records.get(dir.as_os_str()).cloned();
        drop(records);
        classify(data, rec)
    }
    pub fn status(&self, dir: impl AsRef<Path>) -> Result<(DirStatus, Option<Record>)> {
        let in_ = self.inspect(dir)?;
        Ok((in_.status, in_.record))
    }
    pub fn inspect_all(&self) -> Result<Vec<Inspection>> {
        let records = self.list()?;
        let by_dir: BTreeMap<_, _> = records.iter().map(|r| (r.dir.as_os_str(), r)).collect();
        Ok(records
            .iter()
            .map(|record| {
                let result = (|| {
                    let dir = absolute(&record.dir).map_err(|e| e.context("resolving path"))?;
                    classify(
                        read_snapshot(&dir.join(".cronrc")),
                        by_dir.get(dir.as_os_str()).map(|r| (*r).clone()),
                    )
                })();
                match result {
                    Ok(in_) => Inspection {
                        record: record.clone(),
                        status: Some(in_.status),
                        snapshot: in_.snapshot,
                        error: None,
                    },
                    Err(e) => Inspection {
                        record: record.clone(),
                        status: None,
                        snapshot: None,
                        error: Some(e),
                    },
                }
            })
            .collect())
    }
    /// Parse each approved snapshot after one store load, retaining every skipped reason.
    pub fn schedulable(&self) -> Result<(Vec<Directory>, Vec<Skipped>)> {
        let mut ready = Vec::new();
        let mut skipped = Vec::new();
        for inspection in self.inspect_all()? {
            let inspection = match inspection.assess() {
                Ok(value) => value,
                Err(value) => {
                    skipped.push(*value);
                    continue;
                }
            };
            match cronrc::parse(
                inspection.snapshot.as_deref().unwrap_or_default(),
                &inspection.record.path,
            ) {
                Ok(file) => ready.push(Directory {
                    record: inspection.record,
                    file,
                }),
                Err(error) => skipped.push(Skipped {
                    status: DirStatus::Invalid,
                    problem: Error::Message(error).at("parsing ", &inspection.record.path),
                    record: inspection.record,
                }),
            }
        }
        Ok((ready, skipped))
    }
}
fn load(path: &Path) -> Result<Records> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x02000000).share_mode(3); // FILE_FLAG_BACKUP_SEMANTICS
    }
    let mut file = options.open(path).map_err(|e| io_at("open", path, e))?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|e| io_at("read", path, e))?;
    let list: Option<Vec<Record>> =
        serde_json::from_slice(&data).map_err(|e| Error::Message(e.to_string()))?;
    Ok(list
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.dir.as_os_str().to_owned(), r))
        .collect())
}
fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new("."))
}

#[cfg(not(windows))]
fn replace_store_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(windows)]
fn replace_store_file(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, path::Prefix};
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};

    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let mut name: Vec<_> = path.as_os_str().encode_wide().collect();
        if name.contains(&0) {
            return Err(io::Error::from_raw_os_error((1 << 29) + 39));
        }
        // Store paths are already lexical absolute paths. Keep device/verbatim
        // paths intact, and extend long disk/UNC paths without resolving links.
        if name.len() >= 248
            && let Some(Component::Prefix(prefix)) = path.components().next()
        {
            match prefix.kind() {
                Prefix::Disk(_) => {
                    drop(name.splice(..0, r"\\?\".encode_utf16()));
                }
                Prefix::UNC(_, _) => {
                    drop(name.splice(..2, r"\\?\UNC\".encode_utf16()));
                }
                _ => (),
            }
        }
        name.push(0);
        Ok(name)
    };
    let source = wide(source)?;
    let destination = wide(destination)?;
    // Go uses MoveFileExW without the POSIX replacement fallback in fs::rename.
    // SAFETY: both owned UTF-16 buffers are NUL-terminated and live for the call.
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

enum Snapshot {
    Bytes(Vec<u8>),
    Missing,
    NotRegular,
}
fn read_snapshot(path: &Path) -> Result<Snapshot> {
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(io_at(
            "open",
            path,
            io::Error::from_raw_os_error(if cfg!(windows) { (1 << 29) + 39 } else { 22 }),
        ));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) => {
            if fs::metadata(path).is_ok_and(|m| !m.is_file()) {
                return Ok(Snapshot::NotRegular);
            }
            if e.kind() == io::ErrorKind::NotFound {
                return Ok(Snapshot::Missing);
            }
            return Err(io_at("open", path, e));
        }
    };
    if !file
        .metadata()
        .map_err(|e| io_at("stat", path, e))?
        .is_file()
    {
        return Ok(Snapshot::NotRegular);
    }
    let mut bytes = Vec::new();
    file.take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_at("read", path, e))?;
    if bytes.len() > 1 << 20 {
        return Err(Error::Message("larger than 1048576 bytes".into()));
    }
    Ok(Snapshot::Bytes(bytes))
}
pub fn compute_hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn classify(data: Result<Snapshot>, rec: Option<Record>) -> Result<Inspected> {
    let data = data.map_err(|e| e.context("checking .cronrc"))?;
    let (status, record, snapshot) = match data {
        Snapshot::Missing => (
            if rec.is_some() {
                DirStatus::Orphan
            } else {
                DirStatus::MissingCronrc
            },
            rec,
            None,
        ),
        Snapshot::NotRegular => (DirStatus::MissingCronrc, None, None),
        Snapshot::Bytes(bytes) => {
            let status = match &rec {
                None => DirStatus::Unauthorized,
                Some(r) if r.hash != compute_hash(&bytes) => DirStatus::Changed,
                _ => DirStatus::Allowed,
            };
            (status, rec, Some(bytes))
        }
    };
    Ok(Inspected {
        status,
        record,
        snapshot,
    })
}
fn create_dir_durably(dir: &Path) -> Result<()> {
    let mut missing = Vec::new();
    let mut current = dir;
    loop {
        match fs::metadata(current) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(current),
            Err(e) => return Err(io_at("stat", current, e)),
        }
        let next = parent(current);
        if next == current {
            break;
        }
        current = next;
    }
    if fs::metadata(dir).is_ok_and(|m| !m.is_dir()) {
        return Err(io_at(
            "mkdir",
            dir,
            io::Error::from_raw_os_error(if cfg!(windows) { 3 } else { 20 }),
        ));
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o755);
    }
    builder.create(dir).map_err(|e| io_at("mkdir", dir, e))?;
    for created in missing {
        sync_dir(parent(created))?;
    }
    Ok(())
}
fn remove_stale(path: &Path) {
    let Ok(entries) = fs::read_dir(parent(path)) else {
        return;
    };
    let mut prefix = path.file_name().unwrap_or_default().to_os_string();
    prefix.push(".");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let bytes = name.as_encoded_bytes();
        let Some(random) = bytes
            .strip_prefix(prefix.as_encoded_bytes())
            .and_then(|s| s.strip_suffix(b".tmp"))
        else {
            continue;
        };
        if !random.is_empty() && random.iter().all(u8::is_ascii_digit) {
            // Go os.Remove also removes empty directories, never recursive trees.
            if fs::remove_file(entry.path()).is_err() {
                let _ = fs::remove_dir(entry.path());
            }
        }
    }
}
fn create_temp(path: &Path) -> Result<(File, PathBuf)> {
    for _ in 0..10000 {
        let random = getrandom::u32().map_err(|e| Error::Message(e.to_string()))?;
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{random}.tmp"));
        let tmp = parent(path).join(name);
        let mut options = OpenOptions::new();
        options.write(true).read(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3);
        }
        match options.open(&tmp) {
            Ok(f) => return Ok((f, tmp)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_at("open", &tmp, e)),
        }
    }
    Err(Error::Message("too many temporary file collisions".into()))
}
fn close(file: File, path: &Path) -> Result<()> {
    LockFile::from_file(file, path).close().map_err(Error::Io)
}
fn sync_file(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: live borrowed descriptor, no pointer arguments. Go falls back
        // to fsync only when F_FULLFSYNC is unsupported.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ENOTSUP) {
            return Err(error);
        }
        // SAFETY: live borrowed descriptor; fsync does not consume ownership.
        if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(not(target_os = "macos"))]
    file.sync_all()
}
pub fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
    #[cfg(unix)]
    {
        let file = File::open(path).map_err(|e| io_at("open", path, e))?;
        let sync=sync_file(&file).or_else(|e| {
            if matches!(e.raw_os_error(),Some(code) if code==libc::EINVAL || code==libc::ENOTSUP || code==libc::EOPNOTSUPP) {Ok(())} else {Err(e)}
        }).map_err(|e|io_at("sync",path,e));
        let closed = close(file, path);
        sync.and(closed)
    }
}
