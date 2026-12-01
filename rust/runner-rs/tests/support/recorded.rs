//! Data-only characterization adapter. Every decision and run uses native code.
use history_rs::history::{self, Filter, Log};
use runner_rs::runner::{Context, ExecOptions, Runner};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use store_rs::store::Store;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    content: String,
    command: String,
    mode: String,
    history: String,
    stdin: String,
    extra: BTreeMap<String, String>,
    cancel: bool,
    max: i64,
    broken: bool,
}
struct Sink {
    bytes: Vec<u8>,
    broken: bool,
}
impl Write for Sink {
    fn write(&mut self, p: &[u8]) -> io::Result<usize> {
        if self.broken {
            Err(io::Error::other("writer failed"))
        } else {
            self.bytes.extend_from_slice(p);
            Ok(p.len())
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn invalid(_: impl std::fmt::Display) -> String {
    "invalid scenario input".into()
}
fn transport_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn path_bytes(path: &std::path::Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}
fn command_os(bytes: &[u8]) -> std::ffi::OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(bytes.to_vec())
    }
    #[cfg(windows)]
    {
        history::GoString::from(bytes.to_vec()).text().into()
    }
}
fn fixture_result<T>(
    operation: &'static str,
    path: &std::path::Path,
    result: io::Result<T>,
) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(filelock_rs::filelock::Error::Path {
            operation,
            path: path.into(),
            error: Box::new(error.into()),
        }
        .to_string()),
    }
}
/// Data boundary for the real native runner, never a reference-result oracle.
pub fn scenario(data: String) -> Result<String, String> {
    let input: Input = serde_json::from_str(&data).map_err(invalid)?;
    let content = hex::decode(input.content).map_err(invalid)?;
    let command = hex::decode(input.command).map_err(invalid)?;
    let stdin = hex::decode(input.stdin).map_err(invalid)?;
    let fixture = tempfile::Builder::new()
        .prefix("runner-reference-")
        .tempdir()
        .map_err(transport_error)?;
    let root = fixture.path();
    let dir = root.join("project");
    let path = dir.join(".cronrc");
    let state = root.join("allowed.json");
    std::fs::create_dir(&dir).map_err(transport_error)?;
    std::fs::write(&path, &content).map_err(transport_error)?;
    let records = if ["unauthorized", "missing"].contains(&input.mode.as_str()) {
        json!([])
    } else {
        json!([{"dir":dir,"path":path,"hash":cronrc_rs::port::raw::compute_hash(&content),"allowed_at":"0001-01-01T00:00:00Z"}])
    };
    std::fs::write(&state, records.to_string()).map_err(transport_error)?;
    let store = Store::new(&state).map_err(transport_error)?;
    match input.mode.as_str() {
        "changed" => {
            std::fs::write(&path, [content.as_slice(), b"\n"].concat()).map_err(transport_error)?
        }
        "missing" | "orphan" => std::fs::remove_file(&path).map_err(transport_error)?,
        "loop" => {
            std::fs::remove_file(&path).map_err(transport_error)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(".cronrc", &path).map_err(transport_error)?;
            #[cfg(windows)]
            std::os::windows::fs::symlink_file(".cronrc", &path).map_err(transport_error)?;
        }
        "corruptstore" => std::fs::write(&state, b"{").map_err(transport_error)?,
        _ => (),
    }
    let log = Log::new(root.join("runs"));
    if input.history == "broken" {
        std::fs::write(log.root(), b"").map_err(transport_error)?;
    }
    let out = Arc::new(Mutex::new(Sink {
        bytes: vec![],
        broken: input.broken,
    }));
    let err = Arc::new(Mutex::new(Vec::new()));
    let mut started_id = String::new();
    let mut callback_error = None;
    let mut on_start = |id: &history::GoString| {
        started_id = id.text();
        if input.history == "finish-fail" {
            let meta = log
                .root()
                .join(history::task_id(path_bytes(&dir), &command))
                .join(id.text())
                .join("meta.json");
            callback_error = fixture_result("remove", &meta, std::fs::remove_file(&meta))
                .and_then(|()| fixture_result("mkdir", &meta, std::fs::create_dir(&meta)))
                .err();
        } else if input.history == "prune-fail" {
            let destination = root.join("runs-moved");
            callback_error = match std::fs::rename(log.root(), &destination) {
                Ok(()) => fixture_result("open", log.root(), std::fs::write(log.root(), b"")),
                Err(e) => Err(format!(
                    "rename {} {}: {}",
                    log.root().display(),
                    destination.display(),
                    filelock_rs::filelock::Error::Os(e)
                )),
            }
            .err();
        }
    };
    let ctx = Context::default();
    if input.cancel {
        ctx.cancel();
    }
    let mut reader = stdin.as_slice();
    let mut opts = ExecOptions::new(&dir, command_os(&command));
    opts.stdin = Some(&mut reader);
    opts.stdout = Some(out.clone());
    opts.stderr = Some(err.clone());
    opts.extra_env = input
        .extra
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    opts.history = (!input.history.is_empty()).then_some(&log);
    opts.trigger = "manual".into();
    opts.max_output_bytes = input.max;
    opts.grace = Duration::from_millis(100);
    opts.on_start = Some(&mut on_start);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(transport_error)?;
    let result = runtime.block_on(Runner::new(&store).exec(&ctx, opts));
    if let Some(e) = callback_error {
        return Err(e.replace(root.to_string_lossy().as_ref(), "$ROOT"));
    }
    let normalize = |b: &[u8]| {
        let replace = |data: Vec<u8>, from: &[u8], to: &[u8]| {
            let mut out = vec![];
            let mut start = 0;
            while let Some(at) = data[start..].windows(from.len()).position(|w| w == from) {
                out.extend_from_slice(&data[start..start + at]);
                out.extend_from_slice(to);
                start += at + from.len();
            }
            out.extend_from_slice(&data[start..]);
            out
        };
        let b = replace(b.to_vec(), &path_bytes(root), b"$ROOT");
        let b = replace(
            b,
            history::task_id(path_bytes(&dir), &command).as_bytes(),
            b"$TASK",
        );
        let b = if started_id.is_empty() {
            b
        } else {
            replace(b, started_id.as_bytes(), b"$RUN")
        };
        let re = regex::bytes::Regex::new(r"meta\.json\.[0-9]+\.tmp").map_err(transport_error)?;
        Ok::<_, String>(hex::encode(
            re.replace_all(&b, b"meta.json.$RANDOM.tmp".as_slice()),
        ))
    };
    let mut runs = vec![];
    if !["", "broken", "finish-fail", "prune-fail"].contains(&input.history.as_str()) {
        for run in log.list(&Filter::default()).map_err(transport_error)? {
            let mut output = vec![];
            log.write_output(&mut output, &run, 0)
                .map_err(transport_error)?;
            let warnings = if run.warnings.is_empty() {
                Value::Null
            } else {
                json!(run.warnings.iter().map(|s| s.text()).collect::<Vec<_>>())
            };
            runs.push(json!({"status":run.status.text(),"exit_code":run.exit_code,"error":normalize(run.error.as_bytes())?,"warnings":warnings,"truncated":run.truncated,"output":normalize(&output)?}));
        }
    }
    let error = result.as_ref().err();
    let output = out.lock().map_err(transport_error)?;
    let stderr = err.lock().map_err(transport_error)?;
    let mut answer = json!({"out":normalize(&output.bytes)?,"err":normalize(&stderr)?,"error":normalize(error.map_or(b"",|e|e.error_bytes()))?,"exit_code":error.and_then(|e|e.exit_code()),"cancelled":error.is_some_and(|e|e.is_cancelled()),"started":!started_id.is_empty(),"runs":runs});
    answer.sort_all_objects();
    fixture.close().map_err(transport_error)?;
    Ok(answer.to_string())
}
