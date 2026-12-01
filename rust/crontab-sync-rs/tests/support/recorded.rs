//! Fixture-only bridge; application consumers use the native `sync` module.
#![forbid(unsafe_code)]
use cronrc_rs::port::native::Task;
use crontab_sync_rs::sync::{self, Error, Invocation};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use store_rs::store::Store;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Specification {
    operation: String,
    bin: Option<String>,
    store: Option<String>,
    config: Option<String>,
    directories: Vec<DirectorySpec>,
    existing: String,
    read_error: String,
    write_error: String,
    missing: bool,
    lock_fault: String,
    store_fault: String,
    cwd_gone: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct DirectorySpec {
    dir: String,
    path: String,
    tasks: Vec<TaskSpec>,
    content: String,
    mutation: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct TaskSpec {
    schedule: String,
    command: String,
}
#[derive(Serialize)]
struct Skipped {
    dir: String,
    status: String,
    error: String,
}
#[derive(Default, Serialize)]
struct Observation {
    block: String,
    count: usize,
    skipped: Vec<Skipped>,
    error: String,
    errno: i32,
    content: String,
    calls: String,
    lock: bool,
}

fn path(bytes: Vec<u8>) -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(bytes).into())
    }
    #[cfg(windows)]
    {
        let mut text = String::new();
        for chunk in bytes.utf8_chunks() {
            text.push_str(chunk.valid());
            text.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
        }
        Ok(text.into())
    }
}
fn replace(bytes: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return bytes.to_vec();
    }
    let mut output = Vec::new();
    let mut rest = bytes;
    while let Some(at) = rest.windows(needle.len()).position(|part| part == needle) {
        output.extend_from_slice(&rest[..at]);
        output.extend_from_slice(replacement);
        rest = &rest[at + needle.len()..];
    }
    output.extend_from_slice(rest);
    output
}
fn decode(value: &str) -> Result<Vec<u8>, String> {
    hex::decode(value).map_err(error_text)
}
fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn path_value(value: Option<&str>, fallback: &Path, root: &Path) -> Result<PathBuf, String> {
    value.map_or_else(
        || Ok(fallback.into()),
        |value| {
            path(replace(
                &decode(value)?,
                b"{ROOT}",
                root.as_os_str().as_encoded_bytes(),
            ))
        },
    )
}
fn fixture<T>(result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(error_text)
}
fn original_error(message: &str, value: &str) -> String {
    format!(
        "{message} {}",
        cronrc_rs::port::native::quote(value.as_bytes())
    )
}

struct Normalizer<'a> {
    root: &'a Path,
    executable: Option<PathBuf>,
}
impl Normalizer<'_> {
    fn hex(&self, bytes: &[u8]) -> String {
        let bytes = replace(bytes, self.root.as_os_str().as_encoded_bytes(), b"{ROOT}");
        hex::encode(match &self.executable {
            Some(executable) => {
                replace(&bytes, executable.as_os_str().as_encoded_bytes(), b"{EXE}")
            }
            None => bytes,
        })
    }
}
fn generated(
    spec: &Specification,
    root: &Path,
    invocation: Invocation<'_>,
    bin: &[u8],
) -> Result<Result<Vec<u8>, Error>, String> {
    let mut directories = Vec::new();
    for value in &spec.directories {
        let dir = replace(
            &decode(&value.dir)?,
            b"{ROOT}",
            root.as_os_str().as_encoded_bytes(),
        );
        let file_path = replace(
            &decode(&value.path)?,
            b"{ROOT}",
            root.as_os_str().as_encoded_bytes(),
        );
        let tasks = value
            .tasks
            .iter()
            .map(|task| {
                Ok(Task {
                    line_number: 0,
                    schedule: decode(&task.schedule)?,
                    command: decode(&task.command)?,
                    raw: Vec::new(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        directories.push((dir, file_path, tasks));
    }
    if spec.cwd_gone {
        let gone = root.join("gone");
        fixture(fs::create_dir(&gone))?;
        fixture(std::env::set_current_dir(&gone))?;
        fs::remove_dir(&gone).map_err(|error| {
            filelock_rs::filelock::Error::Path {
                operation: "remove",
                path: gone,
                error: Box::new(error.into()),
            }
            .to_string()
        })?;
    }
    let directories: Vec<_> = directories
        .iter()
        .map(|(dir, path, tasks)| sync::BlockDirectory { dir, path, tasks })
        .collect();
    Ok(sync::generate_block_bytes(
        &directories,
        bin,
        invocation.store,
        invocation.config,
    ))
}
fn prepare_store(spec: &Specification, root: &Path, state: &Path) -> Result<Store, String> {
    let store = Store::new(state).map_err(error_text)?;
    for value in &spec.directories {
        let dir = root.join("projects").join(path(decode(&value.dir)?)?);
        let content = decode(&value.content)?;
        let file = dir.join(".cronrc");
        fixture(fs::create_dir_all(&dir))?;
        fixture(fs::write(&file, &content))?;
        store.allow(&dir).map_err(error_text)?;
        match value.mutation.as_str() {
            "changed" => fixture(fs::write(
                &file,
                [content.as_slice(), b"# changed\n"].concat(),
            ))?,
            "missing" => fixture(fs::remove_file(&file))?,
            "orphan" => fixture(fs::remove_dir_all(&dir))?,
            "directory" => {
                fixture(fs::remove_file(&file))?;
                fixture(fs::create_dir(&file))?;
            }
            "denied" => store.deny(&dir).map_err(error_text)?,
            "" => (),
            other => return Err(original_error("unknown fixture mutation", other)),
        }
    }
    let state_dir = store.path().parent().unwrap_or(Path::new("."));
    fixture(fs::create_dir_all(state_dir))?;
    match spec.store_fault.as_str() {
        "missing" => fixture(fs::remove_file(store.path()))?,
        "directory" => {
            fixture(fs::remove_file(store.path()))?;
            fixture(fs::create_dir(store.path()))?;
        }
        "json" => fixture(fs::write(store.path(), b"{"))?,
        "" => (),
        other => return Err(original_error("unknown fixture store fault", other)),
    }
    match spec.lock_fault.as_str() {
        "directory" => fixture(fs::create_dir(state_dir.join("crontab.lock")))?,
        "parent_file" => {
            fixture(fs::remove_dir_all(state_dir))?;
            fixture(fs::write(state_dir, b"blocked"))?;
        }
        "" => (),
        other => return Err(original_error("unknown fixture lock fault", other)),
    }
    Ok(store)
}
fn operate(
    spec: &Specification,
    root: &Path,
    invocation: Invocation<'_>,
    normalizer: &Normalizer<'_>,
    observation: &mut Observation,
) -> Result<Result<(), Error>, String> {
    let store = prepare_store(spec, root, invocation.store)?;
    let table = root.join("table");
    if !spec.missing {
        fixture(fs::write(&table, decode(&spec.existing)?))?;
    }
    let bin_dir = root.join("bin");
    fixture(fs::create_dir(&bin_dir))?;
    let executable = bin_dir.join("crontab");
    fixture(fs::write(
        &executable,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../reference/crontab-sync/crontab.sh"
        )),
    ))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fixture(fs::set_permissions(
            &executable,
            fs::Permissions::from_mode(0o700),
        ))?;
    }
    let mut system = fixture(crontab_rs::native::SystemCrontab::inherited())?;
    for (key, value) in [
        ("PATH", bin_dir.into_os_string()),
        ("TEST_CRONTAB_FILE", table.clone().into_os_string()),
        ("TEST_CRONTAB_READ_ERROR", spec.read_error.clone().into()),
        ("TEST_CRONTAB_WRITE_ERROR", spec.write_error.clone().into()),
        ("TEST_CRONTAB_READ_BARRIER", OsString::new()),
    ] {
        system.environment.insert(key.into(), value);
    }
    let mut skipped = Vec::new();
    let result = match spec.operation.as_str() {
        "preview" => {
            let bin = spec.bin.as_deref().map(decode).transpose()?;
            let bin =
                bin.map(|bytes| replace(&bytes, b"{ROOT}", root.as_os_str().as_encoded_bytes()));
            sync::preview_bytes(
                &store,
                bin.as_deref()
                    .unwrap_or(invocation.bin.as_os_str().as_encoded_bytes()),
                invocation.config,
            )
            .map(|result| {
                observation.block = normalizer.hex(&result.block);
                observation.count = result.scheduled;
                skipped = result.skipped;
            })
        }
        "sync" => sync::sync(&store, invocation.bin, invocation.config, &system).map(|result| {
            observation.count = result.scheduled;
            skipped = result.skipped;
        }),
        "uninstall" => sync::uninstall(store.path().parent().unwrap_or(Path::new(".")), &system),
        other => return Err(original_error("unknown operation", other)),
    };
    observation.skipped = skipped
        .into_iter()
        .map(|skipped| Skipped {
            dir: normalizer.hex(skipped.record.dir.as_os_str().as_encoded_bytes()),
            status: skipped.status.as_str().into(),
            error: normalizer.hex(&skipped.problem.error_bytes()),
        })
        .collect();
    for (path, target) in [
        (table.clone(), &mut observation.content),
        (root.join("table.calls"), &mut observation.calls),
    ] {
        match fs::read(path) {
            Ok(bytes) => *target = normalizer.hex(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    observation.lock = store
        .path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("crontab.lock")
        .exists();
    Ok(result)
}
fn run(spec: &Specification, root: &Path) -> Result<String, String> {
    let bin = path_value(spec.bin.as_deref(), Path::new("/opt/cron-person"), root)?;
    let store = path_value(
        spec.store.as_deref(),
        &root.join("state/allowed.json"),
        root,
    )?;
    let config = path_value(spec.config.as_deref(), &root.join("config.json"), root)?;
    let invocation = Invocation {
        bin: &bin,
        store: &store,
        config: &config,
    };
    let normalizer = Normalizer {
        root,
        executable: if bin.as_os_str().is_empty() {
            std::env::current_exe().ok()
        } else {
            None
        },
    };
    let mut observation = Observation::default();
    let result = if spec.operation == "generate" || spec.operation.is_empty() {
        let bin_bytes = spec.bin.as_deref().map(decode).transpose()?;
        let bin_bytes =
            bin_bytes.map(|bytes| replace(&bytes, b"{ROOT}", root.as_os_str().as_encoded_bytes()));
        generated(
            spec,
            root,
            invocation,
            bin_bytes
                .as_deref()
                .unwrap_or(bin.as_os_str().as_encoded_bytes()),
        )?
        .map(|block| observation.block = normalizer.hex(&block))
    } else {
        operate(spec, root, invocation, &normalizer, &mut observation)?
    };
    if let Err(error) = result {
        observation.error = normalizer.hex(&error.error_bytes());
        observation.errno = error.raw_os_error().unwrap_or_default();
    }
    serde_json::to_string(&observation).map_err(error_text)
}
static SCENARIO: Mutex<()> = Mutex::new(());
/// Genuine fixture observation for rust-anything; no expected outputs enter this function.
pub fn scenario(input: String) -> Result<String, String> {
    let _guard = SCENARIO.lock().map_err(error_text)?;
    let spec = serde_json::from_str(&input).map_err(error_text)?;
    let root = fixture(
        tempfile::Builder::new()
            .prefix("crontab-sync-rust-")
            .tempdir(),
    )?;
    let previous = fixture(std::env::current_dir())?;
    fixture(std::env::set_current_dir(root.path()))?;
    let result = run(&spec, root.path())
        .map_err(|error| error.replace(root.path().to_string_lossy().as_ref(), "{ROOT}"));
    fixture(std::env::set_current_dir(previous))?;
    fixture(root.close())?;
    result
}
