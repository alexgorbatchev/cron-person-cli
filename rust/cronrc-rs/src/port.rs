//! Test-only scalar boundary used by the original-versus-port bridge.
#![forbid(unsafe_code)]
mod english;
pub mod native;
pub mod raw;
mod schedule;
use base64::{
    Engine, alphabet,
    engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig},
};
use native::{parse, parse_file};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Display, path::Path};
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
);

fn encoded_json(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value)
        .map(|text| {
            text.replace('&', "\\u0026")
                .replace('<', "\\u003c")
                .replace('>', "\\u003e")
                .replace('\u{2028}', "\\u2028")
                .replace('\u{2029}', "\\u2029")
        })
        .map_err(message)
}

fn message(error: impl Display) -> String {
    error.to_string()
}

fn decode_content(content: &str) -> Result<Vec<u8>, String> {
    BASE64
        .decode(content.replace(['\r', '\n'], ""))
        .map_err(|_| "invalid content base64".to_owned())
}

/// Describe a system-crontab schedule in English using 24-hour times.
pub fn describe(schedule: String) -> Result<String, String> {
    schedule::describe(&schedule)
}
pub fn hash(content: String) -> Result<String, String> {
    let data = decode_content(&content)?;
    Ok(raw::compute_hash(&data))
}
pub fn parse_bytes(content: String) -> Result<String, String> {
    let data = decode_content(&content)?;
    let file = parse(data.as_slice(), Path::new("/cronrc-reference/.cronrc"))?;
    #[derive(Serialize)]
    struct EncodedTask {
        line: usize,
        schedule: String,
        command: String,
        raw: String,
    }
    #[derive(Serialize)]
    struct EncodedFile {
        hash: String,
        env: BTreeMap<String, String>,
        tasks: Vec<EncodedTask>,
    }
    let value = EncodedFile {
        hash: file.hash,
        env: file
            .env
            .into_iter()
            .map(|(k, v)| (k, BASE64.encode(v)))
            .collect(),
        tasks: file
            .tasks
            .into_iter()
            .map(|t| EncodedTask {
                line: t.line_number,
                schedule: BASE64.encode(t.schedule),
                command: BASE64.encode(t.command),
                raw: BASE64.encode(t.raw),
            })
            .collect(),
    };
    encoded_json(&value)
}

/// Test-only fixture boundary matching the production Go adapter; never wired into the app.
pub fn file_case(content: String, kind: String) -> Result<String, String> {
    let data = decode_content(&content)?;
    let root = tempfile::tempdir().map_err(message)?;
    let root = root.path();
    std::fs::write(root.join(".cronrc"), b"@daily true\n").map_err(message)?;
    let nested = root.join("nested");
    std::fs::create_dir(&nested).map_err(message)?;
    let path = nested.join(".cronrc");
    match kind.as_str() {
        "file" => std::fs::write(&path, &data).map_err(message)?,
        "directory" => std::fs::create_dir(&path).map_err(message)?,
        "missing" => {}
        "symlink" => {
            let target = root.join("target");
            std::fs::write(&target, &data).map_err(message)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &path).map_err(message)?;
            #[cfg(windows)]
            std::os::windows::fs::symlink_file(&target, &path).map_err(message)?;
        }
        _ => return Err("invalid fixture kind".to_owned()),
    }
    let normalize = |text: String| text.replace(&*root.to_string_lossy(), "<fixture>");
    let read = raw::read_file(&path);
    let parsed = parse_file(&path);
    #[derive(Serialize)]
    struct Outcome {
        data: String,
        read_error: String,
        parse_error: String,
        hash: String,
        found: String,
    }
    let value = Outcome {
        data: BASE64.encode(read.as_deref().unwrap_or(&[])),
        read_error: read
            .err()
            .map(|e| normalize(e.to_string()))
            .unwrap_or_default(),
        parse_error: parsed
            .as_ref()
            .err()
            .map(|e| normalize(e.to_string()))
            .unwrap_or_default(),
        hash: parsed.map(|f| f.hash).unwrap_or_default(),
        found: raw::find_cronrc(&nested)
            .map_err(message)?
            .map(|p| normalize(p.to_string_lossy().into_owned()))
            .unwrap_or_default(),
    };
    encoded_json(&value)
}
