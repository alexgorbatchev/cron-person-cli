//! Data adapters that exercise the native history implementation.
#![forbid(unsafe_code)]
use crate::{history::*, platform};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{collections::BTreeMap, fs, io::Write};
fn unbase64(value: String) -> std::result::Result<Vec<u8>, base64::DecodeError> {
    use base64::engine::{GeneralPurpose, GeneralPurposeConfig};
    GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
    )
    .decode(
        value
            .bytes()
            .filter(|b| !matches!(b, b'\r' | b'\n'))
            .collect::<Vec<_>>(),
    )
}
pub fn task_id_bytes(dir: String, command: String) -> std::result::Result<String, String> {
    let dir = unbase64(dir).map_err(|_| "invalid dir base64")?;
    let command = unbase64(command).map_err(|_| "invalid command base64")?;
    Ok(task_id(dir, command))
}
pub fn store_dir_bytes(path: String) -> std::result::Result<String, String> {
    let path = unbase64(path).map_err(|_| "invalid path base64")?;
    Ok(
        STANDARD.encode(platform::bytes(&dir_for_store(platform::path(
            &path.into(),
        )))),
    )
}
pub fn decode_run(data: String) -> std::result::Result<String, String> {
    let data = unbase64(data).map_err(|_| "invalid data base64")?;
    let run = Run::from_json(&data).map_err(|e| e.to_string())?;
    // INFALLIBLE: encode_run emits only valid UTF-8 JSON, including byte replacements.
    Ok(String::from_utf8(run.json().map_err(|e| e.to_string())?).expect("JSON is UTF-8"))
}
pub fn duration_run(data: String) -> std::result::Result<String, String> {
    let data = unbase64(data).map_err(|_| "invalid data base64")?;
    Ok(Run::from_json(&data)
        .map_err(|e| e.to_string())?
        .duration()
        .to_string())
}
pub fn scenario(name: String) -> std::result::Result<String, String> {
    scenario_inner(&name).map_err(|e| e.to_string())
}
fn scenario_inner(name: &str) -> Result<String> {
    if ![
        "success",
        "failed",
        "signal",
        "spawn",
        "reject",
        "truncated",
        "interleave",
        "partial",
        "bytes",
    ]
    .contains(&name)
    {
        return Err(Error::new("unknown scenario"));
    }
    let root = tempfile::Builder::new()
        .prefix("rust-history-port-")
        .tempdir()
        .map_err(|e| Error::new(e.to_string()))?;
    let log = Log::new(root.path());
    let mut options = StartOptions {
        dir: "/srv/a<&>".into(),
        command: "printf x\0y".into(),
        trigger: TRIGGER_MANUAL.into(),
        warnings: vec!["initial".into()],
        ..StartOptions::default()
    };
    if name == "truncated" {
        options.max_output_bytes = 30;
    }
    if name == "bytes" {
        options.dir = vec![b'/', 0xff, 0xe2, 0x82].into();
        options.command = vec![0, 0xfe].into();
    }
    let rec = log.start(options)?;
    let running = log.get(rec.id().clone())?;
    let run_dir = log.output_path(&running).parent().unwrap().to_path_buf();
    let read = |path: &std::path::Path| fs::read(path).map_err(|e| Error::new(e.to_string()));
    let initial = read(&run_dir.join(META))?;
    let task = read(&run_dir.parent().unwrap().join(TASK))?;
    let write = |mut writer: StreamWriter, bytes: &[u8]| {
        writer
            .write_all(bytes)
            .map_err(|e| Error::new(e.to_string()))
    };
    match name {
        "interleave" => {
            write(rec.stdout(), b"first")?;
            write(
                rec.stderr(),
                &[b"warning\n".as_slice(), &vec![b'e'; 65546], b"\n"].concat(),
            )?;
            write(rec.stdout(), b" done\nlast")?;
        }
        "partial" => {
            write(rec.stdout(), &vec![b'q'; 65536])?;
            write(rec.stderr(), b"pending")?;
        }
        "bytes" => write(rec.stdout(), &[0xff, 0, 0xe2, 0x82, b'\n', b'\n'])?,
        _ => {
            for line in [b"first\n".as_slice(), b"second\n", b"third\n", b"fourth\n"] {
                write(rec.stdout(), line)?;
            }
        }
    }
    rec.warn("later\u{2028}warning");
    match name {
        "failed" => rec.finish(Some(&TaskError::exit("exit status 7", 7)))?,
        "signal" => rec.finish(Some(&TaskError::new("signal: killed")))?,
        "spawn" => rec.finish(Some(&TaskError::new("shell missing")))?,
        "reject" => rec.reject("unauthorized")?,
        _ => rec.finish(None)?,
    }
    let run = log.get(rec.id().clone())?;
    let final_meta = read(&run_dir.join(META))?;
    let output = read(&run_dir.join(OUTPUT))?;
    let mut tail = Vec::new();
    log.write_output(&mut tail, &run, 2)?;
    let listed = log
        .list(&Filter {
            dir: run.dir.clone(),
            limit: 1,
            ..Filter::default()
        })?
        .len();
    let normalize = |b: &[u8]| {
        String::from_utf8(b.to_vec())
            .expect("JSON UTF-8")
            .replace(&run.id.text(), "RUN")
            .replace(&run.started_at.format(), "START")
            .replace(&run.finished_at.format(), "FINISH")
    };
    let mut result = BTreeMap::new();
    result.insert("initial", serde_json::json!(normalize(&initial)));
    result.insert("final", serde_json::json!(normalize(&final_meta)));
    result.insert("task", serde_json::json!(String::from_utf8(task).unwrap()));
    result.insert("output", serde_json::json!(STANDARD.encode(output)));
    result.insert("tail", serde_json::json!(STANDARD.encode(tail)));
    result.insert("running", serde_json::json!(running.status.text()));
    let id = rec.id().as_bytes();
    let valid = run_started(rec.id()).is_some()
        && id.len() == 32
        && id[24..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
    result.insert("id_valid", serde_json::json!(valid));
    result.insert("duration_positive", serde_json::json!(run.duration() > 0));
    result.insert("listed", serde_json::json!(listed));
    serde_json::to_string(&result).map_err(|e| Error::new(e.to_string()))
}
