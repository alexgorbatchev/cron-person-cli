#![cfg(unix)]
#[path = "support/recorded.rs"]
mod recorded;

use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn scenario(command: &[u8], options: Value) -> Result<Value> {
    let mut request = json!({
        "content": hex::encode(b"SHELL=/bin/sh\n@daily true\n"),
        "command": hex::encode(command),
    });
    for (key, value) in options
        .as_object()
        .ok_or("scenario options must be an object")?
    {
        request[key] = value.clone();
    }
    let answer = recorded::scenario(request.to_string())?;
    Ok(serde_json::from_str(&answer)?)
}

fn bytes(value: &Value) -> Result<Vec<u8>> {
    Ok(hex::decode(
        value.as_str().ok_or("expected hexadecimal bytes")?,
    )?)
}

#[test]
fn malformed_input_is_rejected_before_a_fixture_or_task_is_started() {
    for request in [
        "{",
        "null",
        r#"{"command":3}"#,
        r#"{"content":"x"}"#,
        r#"{"command":"x"}"#,
        r#"{"stdin":"x"}"#,
    ] {
        assert_eq!(
            recorded::scenario(request.into()),
            Err("invalid scenario input".into()),
            "{request}"
        );
    }
}

#[test]
fn refused_commands_have_a_completed_blocked_record_without_task_output() -> Result<()> {
    let answer = scenario(
        b"printf must-not-execute",
        json!({"mode":"unauthorized","history":"ok"}),
    )?;
    assert_eq!(answer["out"], "");
    assert_eq!(answer["err"], "");
    assert_eq!(answer["started"], true);
    assert_eq!(answer["cancelled"], false);
    assert!(answer["exit_code"].is_null());
    let error = String::from_utf8(bytes(&answer["error"])?)?;
    assert!(error.contains("$ROOT/project"), "{error}");
    assert!(error.contains("is unauthorized"), "{error}");
    let runs = answer["runs"].as_array().ok_or("missing run list")?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "blocked");
    assert_eq!(runs[0]["error"], answer["error"]);
    assert_eq!(runs[0]["output"], "");
    assert!(runs[0]["exit_code"].is_null());
    assert!(runs[0]["warnings"].is_null());
    Ok(())
}

#[test]
fn caller_output_failure_does_not_discard_binary_history_capture() -> Result<()> {
    let answer = scenario(
        b"printf '\\377\\000finished'",
        json!({"broken":true,"history":"ok"}),
    )?;
    assert_eq!(answer["out"], "");
    assert_eq!(answer["error"], "");
    assert_eq!(answer["started"], true);
    let runs = answer["runs"].as_array().ok_or("missing run list")?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "succeeded");
    assert_eq!(runs[0]["exit_code"], 0);
    assert_eq!(
        bytes(&runs[0]["output"])?.as_slice(),
        b"[out] \xff\0finished\n"
    );
    assert_eq!(runs[0]["truncated"], false);
    Ok(())
}

#[test]
fn caller_environment_and_binary_stdin_reach_the_task_and_its_history() -> Result<()> {
    let answer = scenario(
        b"printf '%s:' \"$VALUE\"; cat",
        json!({
            "history": "ok",
            "extra": {"VALUE": "caller value"},
            "stdin": hex::encode(b"input\0\xff\n"),
        }),
    )?;
    assert_eq!(bytes(&answer["out"])?, b"caller value:input\0\xff\n");
    assert_eq!(answer["err"], "");
    assert_eq!(answer["error"], "");
    assert_eq!(answer["cancelled"], false);
    let runs = answer["runs"].as_array().ok_or("missing run list")?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "succeeded");
    assert_eq!(runs[0]["exit_code"], 0);
    assert_eq!(
        bytes(&runs[0]["output"])?,
        b"[out] caller value:input\0\xff\n"
    );
    Ok(())
}

#[test]
fn fixture_history_faults_are_reported_after_the_task_preserves_its_exit_status() -> Result<()> {
    for (history, diagnostic) in [
        ("broken", "recording run: creating run directory"),
        ("finish-fail", "committing $ROOT/runs/$TASK/$RUN/meta.json"),
        ("prune-fail", "writing $ROOT/runs/$TASK/$RUN/meta.json"),
    ] {
        let answer = scenario(b"printf completed; exit 7", json!({"history":history}))?;
        assert_eq!(bytes(&answer["out"])?, b"completed", "{history}");
        assert_eq!(answer["exit_code"], 7, "{history}");
        assert_eq!(answer["cancelled"], false, "{history}");
        assert_eq!(answer["started"], history != "broken", "{history}");
        assert_eq!(answer["runs"], json!([]), "{history}");
        let error = String::from_utf8(bytes(&answer["error"])?)?;
        assert!(error.contains("exit status 7"), "{history}: {error}");
        assert!(error.contains(diagnostic), "{history}: {error}");
    }
    Ok(())
}
