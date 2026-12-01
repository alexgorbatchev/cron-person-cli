//! Data adapters that exercise the native history implementation.
#![forbid(unsafe_code)]
use crate::history::*;
use base64::{
    Engine,
    engine::{GeneralPurpose, GeneralPurposeConfig, general_purpose::STANDARD},
};
use std::{fs, io::Write};
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
);
fn unbase64(value: String) -> std::result::Result<Vec<u8>, base64::DecodeError> {
    BASE64.decode(value.replace(['\r', '\n'], ""))
}
pub fn task_id_bytes(dir: String, command: String) -> std::result::Result<String, String> {
    let dir = unbase64(dir).map_err(|_| "invalid dir base64")?;
    let command = unbase64(command).map_err(|_| "invalid command base64")?;
    Ok(task_id(dir, command))
}
pub fn store_dir_bytes(path: String) -> std::result::Result<String, String> {
    let path = unbase64(path).map_err(|_| "invalid path base64")?;
    Ok(STANDARD.encode(crate::paths::store_bytes(&path, cfg!(windows))))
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
    match name {
        "success" | "failed" | "signal" | "spawn" | "reject" | "truncated" | "interleave"
        | "partial" | "bytes" => (),
        _ => return Err(Error::new("unknown scenario")),
    }
    let root = tempfile::tempdir().map_err(|e| Error::new(e.to_string()))?;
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
    let write =
        |mut writer: StreamWriter, bytes: &[u8]| writer.write_all(bytes).map_err(Error::from_io);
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
    // Go's Windows wall clock can otherwise finish in the same 15.6 ms tick.
    #[cfg(windows)]
    std::thread::sleep(std::time::Duration::from_millis(20));
    match name {
        "failed" | "signal" => {
            let script = if name == "failed" {
                "exit 7"
            } else {
                "kill -KILL $$"
            };
            rec.finish(process_outcome(script).as_ref())?;
        }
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
    let id = rec.id().as_bytes();
    let valid = run_started(rec.id()).is_some()
        && id.len() == 32
        && id[24..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
    Ok(serde_json::json!({
        "duration_positive": run.duration() > 0,
        "final": normalize(&final_meta),
        "id_valid": valid,
        "initial": normalize(&initial),
        "listed": listed,
        "output": STANDARD.encode(output),
        "running": running.status.text(),
        "tail": STANDARD.encode(tail),
        "task": String::from_utf8(task).expect("task JSON is UTF-8"),
    })
    .to_string())
}

fn process_outcome(script: &str) -> Option<TaskError> {
    match std::process::Command::new("/bin/sh")
        .args(["-c", script])
        .status()
    {
        Ok(status) if status.success() => None,
        Ok(status) => {
            if let Some(code) = status.code() {
                return Some(TaskError::exit(format!("exit status {code}"), code.into()));
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                if status.signal() == Some(libc::SIGKILL) {
                    return Some(TaskError::new("signal: killed"));
                }
            }
            Some(TaskError::new(status.to_string()))
        }
        Err(error) => {
            #[cfg(windows)]
            if error.kind() == std::io::ErrorKind::NotFound {
                return Some(TaskError::new(
                    "exec: \"/bin/sh\": executable file not found in %PATH%",
                ));
            }
            Some(TaskError::new(
                Error::io(error, "fork/exec", std::path::Path::new("/bin/sh")).bytes,
            ))
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn recorded_production_cases() {
    for (number, line) in include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/cases.jsonl"))
        .lines()
        .enumerate()
    {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let args = &case["args"];
        let argument = |index| args[index].as_str().unwrap().to_owned();
        let result = match case["fn"].as_str().unwrap() {
            "TaskIDBytes" => task_id_bytes(argument(0), argument(1)),
            "StoreDirBytes" => store_dir_bytes(argument(0)),
            "DecodeRun" => decode_run(argument(0)),
            "DurationRun" => duration_run(argument(0)),
            "Scenario" => scenario(argument(0)),
            other => panic!("unknown recorded function: {other}"),
        };
        let actual = match result {
            Ok(value) => serde_json::json!({"ok": value}),
            Err(error) => serde_json::json!({"error": error}),
        };
        let expected = if let Some(error) = case.get("error") {
            serde_json::json!({"error": error})
        } else {
            serde_json::json!({"ok": case["ok"]})
        };
        assert_eq!(actual, expected, "case {}: {}", number + 1, line);
    }
}
