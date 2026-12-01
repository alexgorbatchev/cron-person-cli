//! Test-only input adapter; production callers use `export::handle_hook_export`.
#![forbid(unsafe_code)]
use hook_export_rs::export::{self, Options};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use store_rs::store::Store;

static SCENARIOS: Mutex<()> = Mutex::new(());

#[derive(Default, Deserialize)]
#[serde(default)]
struct Scenario {
    agent: bool,
    path: String,
    start: String,
    content: String,
    approve: bool,
    entry: String,
    mutation: String,
    home: String,
    writer: String,
    no_file: bool,
    relative: bool,
    removed_cwd: bool,
}
#[derive(Serialize)]
struct Observation {
    output: String,
    error: String,
    errno: i32,
    calls: usize,
    store_unchanged: bool,
    lock_unchanged: bool,
}
struct Sink {
    bytes: Vec<u8>,
    mode: String,
    calls: usize,
    file: Option<File>,
    path: PathBuf,
}
impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        match self.mode.as_str() {
            "fail" => Err(io::Error::other("hook writer failed")),
            "partial" => {
                self.bytes.extend_from_slice(&bytes[..7]);
                Err(io::Error::other("hook writer failed"))
            }
            "short" => {
                self.bytes.extend_from_slice(&bytes[..7]);
                Ok(7)
            }
            "zero" => Ok(0),
            "closed" => Err(io::Error::other(format!(
                "write {}: file already closed",
                self.path.display()
            ))),
            "file" => match self.file.as_mut() {
                Some(file) => file.write(bytes),
                None => Err(io::Error::other("missing fixture writer")),
            },
            _ => {
                self.bytes.extend_from_slice(bytes);
                Ok(bytes.len())
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn decode(value: &str, fallback: &[u8]) -> Result<Vec<u8>, String> {
    if value.is_empty() {
        return Ok(fallback.to_vec());
    }
    hex::decode(value).map_err(|_| "invalid scenario hex".into())
}
fn path(bytes: Vec<u8>) -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(std::ffi::OsString::from_vec(bytes).into())
    }
    #[cfg(not(unix))]
    {
        // Go's Windows filesystem boundary decodes invalid UTF-8 as RuneError.
        let mut text = String::new();
        for chunk in bytes.utf8_chunks() {
            text.push_str(chunk.valid());
            text.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
        }
        Ok(text.into())
    }
}
fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn io<T>(result: io::Result<T>) -> Result<T, String> {
    result.map_err(message)
}
fn at<T>(operation: &'static str, path: &Path, result: io::Result<T>) -> Result<T, String> {
    result.map_err(|error| {
        filelock_rs::filelock::Error::Path {
            operation,
            path: path.into(),
            error: Box::new(error.into()),
        }
        .to_string()
    })
}
fn mkdir_all(path: &Path) -> Result<(), String> {
    if fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        return Ok(());
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        mkdir_all(parent)?;
    }
    match fs::create_dir(path) {
        Err(_) if fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) => Ok(()),
        result => at("mkdir", path, result),
    }
}
fn join(root: &Path, suffix: &Path) -> Result<PathBuf, String> {
    let bytes = [
        root.as_os_str().as_encoded_bytes(),
        std::path::MAIN_SEPARATOR_STR.as_bytes(),
        suffix.as_os_str().as_encoded_bytes(),
    ]
    .concat();
    path(display_rs::port::clean_path(&bytes, cfg!(windows)))
}
fn snapshot(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|e| e.to_string().into_bytes())
}
fn normalize(root: &Path, bytes: &[u8]) -> String {
    let root = root.as_os_str().as_encoded_bytes();
    let mut result = Vec::new();
    let mut rest = bytes;
    while let Some(i) = rest.windows(root.len()).position(|w| w == root) {
        result.extend_from_slice(&rest[..i]);
        result.extend_from_slice(b"{ROOT}");
        rest = &rest[i + root.len()..];
    }
    result.extend_from_slice(rest);
    hex::encode(result)
}

/// The bridge runs real filesystem effects and the native library on each call.
pub fn scenario(input: String) -> Result<String, String> {
    let _guard = SCENARIOS.lock().map_err(message)?;
    let in_: Scenario = serde_json::from_str(&input).map_err(|_| "invalid scenario")?;
    let rel = path(decode(&in_.path, b"app")?)?;
    let start = path(decode(
        &in_.start,
        rel.join("sub/nested").as_os_str().as_encoded_bytes(),
    )?)?;
    let content = decode(&in_.content, b"@hourly echo original\n")?;
    let root = io(tempfile::Builder::new().prefix("hook-export-").tempdir())?;
    let root_path_text = root.path().to_string_lossy().into_owned();
    let cwd = io(env::current_dir())?;
    let result = run(&in_, root.path(), &rel, &start, &content);
    let restored = io(env::set_current_dir(cwd));
    let cleaned = io(root.close());
    restored?;
    cleaned?;
    result.map_err(|error| error.replace(&root_path_text, "{ROOT}"))
}
fn run(
    in_: &Scenario,
    root: &Path,
    rel: &Path,
    start: &Path,
    content: &[u8],
) -> Result<String, String> {
    let dir = join(root, rel)?;
    let created = mkdir_all(&join(root, start)?);
    if !start.as_os_str().as_encoded_bytes().contains(&0) {
        created?;
    }
    mkdir_all(&dir)?;
    let cron = dir.join(".cronrc");
    if !in_.no_file {
        io(fs::write(root.join(".cronrc"), b"@daily echo fence\n"))?;
    } else {
        for ancestor in root.ancestors().skip(1) {
            let candidate = ancestor.join(".cronrc");
            if candidate.exists() {
                return Err(format!(
                    "no-file fixture blocked by ancestor {}",
                    candidate.display()
                ));
            }
        }
    }
    if !in_.no_file && in_.entry != "missing" {
        match in_.entry.as_str() {
            "directory" => io(fs::create_dir(&cron))?,
            "symlink" => {
                let target = root.join("target");
                io(fs::write(&target, content))?;
                symlink(&target, &cron)?;
            }
            "broken" => symlink(&root.join("absent"), &cron)?,
            _ => io(fs::write(&cron, content))?,
        }
    }
    let state = root.join("allowed.json");
    let st = Store::new(&state).map_err(message)?;
    if !in_.no_file {
        st.allow(root).map_err(message)?;
    }
    if in_.approve {
        st.allow(&dir).map_err(message)?;
    }
    match in_.mutation.as_str() {
        "changed" => io(fs::write(&cron, b"@daily echo changed\r\n"))?,
        "remove" => io(fs::remove_file(&cron))?,
        "oversize" => io(fs::write(&cron, vec![b'x'; (1 << 20) + 1]))?,
        "store-invalid" => io(fs::write(&state, b"not json"))?,
        "store-remove" => io(fs::remove_file(&state))?,
        "store-directory" | "store-loop" => {
            io(fs::remove_file(&state))?;
            if in_.mutation == "store-directory" {
                io(fs::create_dir(&state))?;
            } else {
                symlink(&state, &state)?;
            }
        }
        _ => (),
    }
    let output_path = root.join("warning");
    let file = if matches!(in_.writer.as_str(), "file" | "closed") {
        let file = io(File::create(&output_path))?;
        if in_.writer == "closed" {
            drop(file);
            None
        } else {
            Some(file)
        }
    } else {
        None
    };
    let mut out = Sink {
        bytes: Vec::new(),
        mode: in_.writer.clone(),
        calls: 0,
        file,
        path: output_path.clone(),
    };
    let mut start = if in_.relative {
        io(env::set_current_dir(root))?;
        start.to_owned()
    } else {
        join(root, start)?
    };
    if in_.removed_cwd {
        let gone = root.join("gone");
        io(fs::create_dir(&gone))?;
        io(env::set_current_dir(&gone))?;
        at("remove", &gone, fs::remove_dir(&gone))?;
        start = ".".into();
    }
    let before = snapshot(&state);
    let lock_before = state.with_extension("json.lock").exists();
    let home = match in_.home.as_str() {
        "unset" => None,
        "unclean" => Some(root.join("unused/..")),
        "prefix" => Some(root.join("ap")),
        "foreign" => Some(root.join("elsewhere")),
        "slash" => Some(PathBuf::from(std::path::MAIN_SEPARATOR_STR)),
        _ => Some(root.to_owned()),
    };
    let options = Options {
        agent: in_.agent,
        home: home.as_ref().map(|p| p.as_os_str().as_encoded_bytes()),
    };
    let result = export::handle_hook_export(&st, &start, options, &mut out);
    let output = if matches!(in_.writer.as_str(), "file" | "closed") {
        io(fs::read(output_path))?
    } else {
        out.bytes
    };
    let obs = Observation {
        output: normalize(root, &output),
        error: result
            .as_ref()
            .err()
            .map_or_else(String::new, |e| normalize(root, &e.error_bytes())),
        errno: result
            .as_ref()
            .err()
            .and_then(export::Error::raw_os_error)
            .unwrap_or(0),
        calls: out.calls,
        store_unchanged: before == snapshot(&state),
        lock_unchanged: lock_before == state.with_extension("json.lock").exists(),
    };
    serde_json::to_string(&obs).map_err(message)
}
fn symlink(target: &Path, link: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        io(std::os::unix::fs::symlink(target, link))
    }
    #[cfg(windows)]
    {
        io(std::os::windows::fs::symlink_file(target, link))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err("symlink fixtures unsupported on this platform".into())
    }
}
