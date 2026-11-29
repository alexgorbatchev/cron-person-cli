//! Fixture orchestration only. All authorization behavior is in the native library.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, fs, path::Path};
use store_rs::store::{self, Store};

#[derive(Deserialize)]
pub struct Spec {
    pub path: String,
    pub steps: Vec<Step>,
}
#[derive(Deserialize)]
pub struct Step {
    pub op: String,
    pub path: String,
    pub data: String,
    pub mode: u32,
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("odd hexadecimal input".into());
    }
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            std::str::from_utf8(pair)
                .map_err(|e| e.to_string())
                .and_then(|s| u8::from_str_radix(s, 16).map_err(|e| e.to_string()))
        })
        .collect()
}
fn value(data: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(data).map_err(|e| e.to_string())
}
fn snapshot(data: Option<Vec<u8>>) -> Value {
    match data {
        None => Value::Null,
        Some(b) => json!({"hex":hex(&b),"hash":store::compute_hash(&b)}),
    }
}
fn error(e: impl ToString) -> String {
    e.to_string()
}
pub fn run(input: &str) -> Result<String, String> {
    let spec: Spec = serde_json::from_str(input).map_err(|e| {
        if e.is_eof() {
            "scenario input: unexpected end of JSON input".to_owned()
        } else {
            format!("scenario input: {e}")
        }
    })?;
    let root = tempfile::Builder::new()
        .prefix("rust-store-candidate-")
        .tempdir()
        .map_err(error)?;
    // Resolve the fixture root once so Darwin's /tmp symlink is not observation noise.
    let root_path = root.path().canonicalize().map_err(error)?;
    #[cfg(windows)]
    let root_path = {
        let text = root_path.to_string_lossy();
        std::path::PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
    };
    let cwd = env::current_dir().map_err(error)?;
    env::set_current_dir(&root_path).map_err(error)?;
    let result = run_in_root(spec, &root_path);
    if let Err(error) = env::set_current_dir(cwd) {
        let retained = root.keep();
        return Err(format!(
            "restoring fixture cwd: {error}; retained {}",
            retained.display()
        ));
    }
    root.close().map_err(error)?;
    result
}
fn run_in_root(spec: Spec, root_path: &Path) -> Result<String, String> {
    for key in ["HOME", "USERPROFILE", "XDG_STATE_HOME", "PATH"] {
        // SAFETY: this function runs only in the dedicated single-threaded probe,
        // before any thread creation. Its environment dies with that process.
        unsafe { env::set_var(key, root_path) };
    }
    let expand = |s: &str| s.replace("$ROOT", &root_path.to_string_lossy());
    let encoded_root = serde_json::to_string(&root_path.to_string_lossy()).map_err(error)?;
    let expand_json = |s: &str| s.replace("$ROOT", &encoded_root[1..encoded_root.len() - 1]);
    let path = if spec.path.is_empty() {
        "state/allowed.json".into()
    } else {
        expand(&spec.path)
    };
    let mut st = None;
    let mut results = Vec::new();
    let mut generated_times = Vec::new();
    for step in spec.steps {
        let p = expand(&step.path);
        let data = expand(&step.data);
        let mode = if step.mode == 0 { 0o600 } else { step.mode };
        let result: Result<Value, String> = (|| {
            match step.op.as_str() {
                "new" => {
                    st = None;
                    st = Some(Store::new(&path).map_err(error)?);
                    Ok(Value::Null)
                }
                "default" => value(store::default_store_path().map_err(error)?),
                "env" => {
                    // SAFETY: the fixture probe is single-threaded throughout.
                    unsafe { env::set_var(&step.path, &data) };
                    Ok(Value::Null)
                }
                "mkdir" => {
                    fs::create_dir_all(&p).map_err(|e| io_error("mkdir", &p, e))?;
                    #[cfg(unix)]
                    set_mode(&p, mode)?;
                    Ok(Value::Null)
                }
                "text" | "write" | "replace" => {
                    let mut bytes = if step.op == "text" {
                        expand_json(&step.data).into_bytes()
                    } else {
                        unhex(&data)?
                    };
                    let dest = if step.op == "replace" {
                        bytes = expand_json(&String::from_utf8_lossy(&bytes)).into_bytes();
                        format!("{p}.replacement")
                    } else {
                        p.clone()
                    };
                    let mut options = fs::OpenOptions::new();
                    options.write(true).create(true).truncate(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(mode);
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::OpenOptionsExt;
                        use windows_sys::Win32::Storage::FileSystem::{
                            FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
                        };
                        // Rust and Go both use OPEN_ALWAYS with truncation of
                        // existing files, preserving their creation attributes.
                        options.attributes(if mode & 0o200 == 0 {
                            FILE_ATTRIBUTE_READONLY
                        } else {
                            FILE_ATTRIBUTE_NORMAL
                        });
                    }
                    use std::io::Write;
                    let mut f = options
                        .open(&dest)
                        .map_err(|e| io_error("open", &dest, e))?;
                    f.write_all(&bytes)
                        .map_err(|e| io_error("write", &dest, e))?;
                    if step.op == "replace" {
                        fs::rename(&dest, &p).map_err(error)?;
                    }
                    Ok(Value::Null)
                }
                "remove" => {
                    let removed = fs::remove_file(&p);
                    if let Err(file_error) = removed {
                        fs::remove_dir(&p).map_err(|dir_error| {
                            let error = if fs::metadata(&p).is_ok_and(|info| info.is_dir()) {
                                dir_error
                            } else {
                                file_error
                            };
                            io_error("remove", &p, error)
                        })?;
                    }
                    Ok(Value::Null)
                }
                "chmod" => {
                    set_mode(&p, step.mode)?;
                    Ok(Value::Null)
                }
                "symlink" => {
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(data, p).map_err(error)?;
                    #[cfg(windows)]
                    std::os::windows::fs::symlink_file(data, p).map_err(error)?;
                    Ok(Value::Null)
                }
                "chdir" => {
                    env::set_current_dir(&p).map_err(error)?;
                    Ok(Value::Null)
                }
                "disk" => {
                    let bytes = fs::read(&p).map_err(|e| io_error("open", &p, e))?;
                    let metadata = fs::metadata(&p).map_err(error)?;
                    #[cfg(unix)]
                    let mode = {
                        use std::os::unix::fs::PermissionsExt;
                        metadata.permissions().mode() & 0o777
                    };
                    #[cfg(windows)]
                    let mode = if metadata.permissions().readonly() {
                        0o444
                    } else {
                        0o666
                    };
                    Ok(
                        json!({"bytes":String::from_utf8_lossy(&bytes).replace(&*root_path.to_string_lossy(),"$ROOT"),"mode":mode}),
                    )
                }
                "entries" => {
                    let mut names = fs::read_dir(&p)
                        .map_err(|e| {
                            let e = if cfg!(windows) && e.raw_os_error() == Some(3) {
                                std::io::Error::from_raw_os_error(2)
                            } else {
                                e
                            };
                            io_error("open", &p, e)
                        })?
                        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(error)?;
                    names.sort();
                    value(names)
                }
                "path" | "get" | "list" | "allow" | "deny" | "status" | "inspect" | "all"
                | "schedulable" => {
                    let Some(st) = st.as_ref() else {
                        return Err("scenario has no store".into());
                    };
                    match step.op.as_str() {
                        "path" => value(st.path()),
                        "get" => {
                            let rec = st.get(&p).map_err(error)?;
                            Ok(json!({"found":rec.is_some(),"record":rec}))
                        }
                        "list" => value(st.list().map_err(error)?),
                        "allow" => {
                            let record = st.allow(&p).map_err(error)?;
                            generated_times.push(record.allowed_at.as_str().to_owned());
                            value(record)
                        }
                        "deny" => {
                            st.deny(&p).map_err(error)?;
                            Ok(Value::Null)
                        }
                        "status" => {
                            let (status, record) = st.status(&p).map_err(error)?;
                            Ok(json!({"status":status,"record":record,"snapshot":null}))
                        }
                        "inspect" => {
                            let in_ = st.inspect(&p).map_err(error)?;
                            Ok(
                                json!({"status":in_.status,"record":in_.record,"snapshot":snapshot(in_.snapshot)}),
                            )
                        }
                        "all" => {
                            let ins = st.inspect_all().map_err(error)?;
                            value(ins.into_iter().map(|in_|json!({"record":in_.record,"status":in_.status.map_or(json!(""),|s|json!(s)),"snapshot":snapshot(in_.snapshot),"error":in_.error.map(error)})).collect::<Vec<_>>())
                        }
                        _ => {
                            let (ready, skipped) = st.schedulable().map_err(error)?;
                            let ready: Vec<_> = ready.into_iter().map(|entry| {
                                let file = entry.file;
                                let env: std::collections::BTreeMap<_, _> = file.env.into_iter()
                                    .map(|(k, v)| (k, hex(&v))).collect();
                                let tasks: Vec<_> = file.tasks.into_iter().map(|task| json!({
                                    "line_number": task.line_number,
                                    "schedule": hex(&task.schedule),
                                    "command": hex(&task.command),
                                    "raw": hex(&task.raw)
                                })).collect();
                                json!({"record": entry.record, "file": {"path": file.path, "dir": file.dir,
                                    "hash": file.hash, "env": env, "tasks": tasks}})
                            }).collect();
                            let skipped: Vec<_> = skipped.into_iter().map(|entry| json!({
                                "record": entry.record, "status": entry.status, "problem": entry.problem.to_string()
                            })).collect();
                            Ok(json!({"ready": ready, "skipped": skipped}))
                        }
                    }
                }
                _ => Err(format!("unknown scenario action {:?}", step.op)),
            }
        })();
        // Go returns zero status/record/snapshot values alongside an inspection error.
        let failure_value = match step.op.as_str() {
            "default" => json!(""),
            "get" if st.is_some() => json!({"found":false,"record":null}),
            "status" | "inspect" if st.is_some() => {
                json!({"status":"","record":null,"snapshot":null})
            }
            _ => Value::Null,
        };
        results.push(match result {
            Ok(v) => json!({"op":step.op,"value":v,"error":null}),
            Err(e) => json!({"op":step.op,"value":failure_value,"error":e}),
        });
    }
    let mut text = serde_json::to_string(&ordered(json!(results))).map_err(error)?;
    let mut forms = vec![root_path.to_string_lossy().into_owned()];
    for _ in 0..3 {
        let quoted = serde_json::to_string(forms.last().unwrap()).map_err(error)?;
        forms.push(quoted[1..quoted.len() - 1].to_owned());
    }
    for form in forms.into_iter().rev() {
        text = text.replace(&form, "$ROOT");
    }
    // Invocation-owned random staging names are demonstrated noise in errors.
    for (character, escape) in [
        ('<', "\\u003c"),
        ('>', "\\u003e"),
        ('&', "\\u0026"),
        ('\u{2028}', "\\u2028"),
        ('\u{2029}', "\\u2029"),
    ] {
        text = text.replace(character, escape);
    }
    for timestamp in generated_times {
        text = text.replace(&timestamp, "<allowed-at>");
    }
    if let Some(at) = text.find("allowed.json.") {
        let start = at + "allowed.json.".len();
        let digits = text[start..].bytes().take_while(u8::is_ascii_digit).count();
        if digits != 0 && text[start + digits..].starts_with(".tmp") {
            text.replace_range(start..start + digits, "<random>");
        }
    }
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).map_err(error)?;
    Ok(text)
}
fn set_mode(path: &str, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|e| io_error("chmod", path, e))
    }
    #[cfg(windows)]
    {
        let mut permissions = fs::metadata(path)
            .map_err(|e| io_error("chmod", path, e))?
            .permissions();
        // Windows Go chmod maps only the owner-write bit to READONLY.
        permissions.set_readonly(mode & 0o200 == 0);
        fs::set_permissions(path, permissions).map_err(|e| io_error("chmod", path, e))
    }
}
fn io_error(op: &str, path: &str, e: std::io::Error) -> String {
    format!("{op} {path}: {}", filelock_rs::filelock::Error::Os(e))
}

fn ordered(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(ordered).collect()),
        Value::Object(mut fields) => {
            let mut keys: Vec<_> = fields.keys().cloned().collect();
            if keys.len() == 4 && fields.contains_key("allowed_at") && fields.contains_key("hash") {
                keys = ["dir", "path", "hash", "allowed_at"]
                    .map(String::from)
                    .to_vec();
            } else {
                keys.sort();
            }
            let mut result = serde_json::Map::new();
            for key in keys {
                if let Some(v) = fields.remove(&key) {
                    result.insert(key, ordered(v));
                }
            }
            Value::Object(result)
        }
        other => other,
    }
}
