use config_rs::port::*;

#[test]
fn shared_json_helpers_preserve_bytes_and_use_the_callers_go_type() {
    use serde::Deserialize;
    use serde_json::value::RawValue;

    let original = b"[\"\xff\",\"\\ud800\"]";
    let (text, offsets) = json::text(original);
    assert_eq!(text, "[\"\u{fffd}\",\"\\ufffd\"]");
    assert_eq!(&offsets[2..5], &[2, 2, 2]);
    assert_eq!(
        json::quote("a\n\u{7}\u{2028}'", '\''),
        "'a\\n\\a\\u2028\\''"
    );
    assert!(b" \t\r\n".iter().copied().all(json::space));
    assert!(!json::space(0x0b));
    assert_eq!(
        json::structure(br#"{"quoted":"[", "items":["#),
        Ok(Some(b'['))
    );

    let original = b"01";
    let (text, offsets) = json::text(original);
    let error = <&RawValue>::deserialize(&mut serde_json::Deserializer::from_str(&text))
        .expect_err("leading-zero number");
    assert_eq!(
        json::syntax(
            &error,
            &text,
            original,
            &offsets,
            "dashboard.EditTaskRequest"
        ),
        "json: cannot unmarshal number into Go value of type dashboard.EditTaskRequest"
    );
    assert_eq!(
        parse(original, "CONFIG")
            .expect_err("config number")
            .to_string(),
        "parsing config CONFIG: json: cannot unmarshal number into Go value of type config.Config"
    );
}

#[test]
#[cfg(unix)]
fn recorded_original_config_behavior() {
    let mut failures = Vec::new();
    for (index, line) in include_str!("../cases.jsonl").lines().enumerate() {
        let case: serde_json::Value = serde_json::from_str(line).expect("recorded original JSON");
        let args = &case["args"];
        let string = |index| args[index].as_str().unwrap().to_owned();
        let result = match case["fn"].as_str().unwrap() {
            "Defaults" => defaults(),
            "LoadCase" => load_case(string(0), string(1)),
            "DefaultPathCase" => {
                default_path_case(string(0), string(1), args[2].as_bool().unwrap())
            }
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
        if actual != expected {
            failures.push(format!("case {index}: {case}\nactual {actual}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn file_load_defaults_and_limits() {
    let root = tempfile::tempdir().expect("fixture directory");
    let file = root.path().join("config.json");
    assert_eq!(load(&file).expect("missing config"), Config::default());
    std::fs::write(
        &file,
        br#"{"history":{"retention_days":0,"max_run_mb":0,"max_size_mb":3}}"#,
    )
    .expect("write config");
    let cfg = load(&file).expect("load partial config");
    assert_eq!(cfg.history.max_output_bytes(), 0);
    assert_eq!(cfg.history.retention(), (0, 3 << 20));
    let max = History {
        retention_days: i64::MAX,
        max_size_mb: i64::MAX,
        max_run_mb: i64::MAX,
    };
    assert_eq!(max.retention(), (-86_400_000_000_000, -(1 << 20)));
    assert_eq!(max.max_output_bytes(), -(1 << 20));
    assert!(load(root.path()).is_err());
    root.close().expect("remove fixture");
}

#[test]
fn invalid_environment_inputs_do_not_become_paths() {
    assert_eq!(
        default_path("bad\0xdg", Some("home")),
        Err("invalid environment XDG_CONFIG_HOME".into())
    );
    assert!(default_path("", Some("bad\0home")).is_err());
}

#[test]
fn unicode_replacement_and_duplicate_merge() {
    let cfg = parse(
        r#"{"HISTORY":{"retention_days":1},"history":{"max_ſize_mb":3,"max_run_mb":null}}"#
            .as_bytes(),
        "CONFIG",
    )
    .expect("Unicode simple fold");
    assert_eq!(
        cfg.history,
        History {
            retention_days: 1,
            max_size_mb: 3,
            max_run_mb: 10
        }
    );
    assert!(
        parse(br#"{"unknown":"\ud800"}"#, "CONFIG")
            .expect_err("unknown key")
            .to_string()
            .contains("unknown field")
    );
    let cfg = parse(
        br#"{"history":{"max_run_mb":2,"max_run_mb":null}}"#,
        "CONFIG",
    )
    .expect("null keeps prior value");
    assert_eq!(cfg.history.max_run_mb, 2);
}

#[cfg(unix)]
#[path = "support/path_fixture.rs"]
mod path_fixture;

#[cfg(unix)]
#[test]
fn native_unix_paths_preserve_bytes() {
    use std::{
        error::Error as _,
        ffi::OsString,
        os::unix::ffi::{OsStrExt, OsStringExt},
    };
    let root = tempfile::tempdir().expect("fixture directory");
    let path = path_fixture::create(root.path(), b"config-\xff", |path| {
        std::fs::create_dir(path)
    });
    let error = load(&path).expect_err("directory is not a file");
    let mut expected = b"reading config ".to_vec();
    expected.extend_from_slice(path.as_os_str().as_bytes());
    expected.extend_from_slice(b": read ");
    expected.extend_from_slice(path.as_os_str().as_bytes());
    expected.extend_from_slice(b": is a directory");
    assert_eq!(error.error_bytes(), expected);
    assert!(error.source().is_some());
    assert_eq!(
        error.to_string().contains('\u{fffd}'),
        path.as_os_str().as_bytes().contains(&0xff)
    );
    std::fs::remove_dir(&path).expect("remove directory fixture");
    std::fs::write(&path, br#"{"unknown":1}"#).expect("invalid configuration fixture");
    let error = load(&path).expect_err("unknown field");
    let mut expected = b"parsing config ".to_vec();
    expected.extend_from_slice(path.as_os_str().as_bytes());
    expected.extend_from_slice(br#": json: unknown field "unknown""#);
    assert_eq!(error.error_bytes(), expected);
    assert!(error.source().is_none());
    let xdg = root.path().join(OsString::from_vec(b"xdg-\xff".to_vec()));
    assert_eq!(
        default_path_os(xdg.as_os_str(), None).expect("native default path"),
        xdg.join("cron-person/config.json")
    );
    root.close().expect("remove fixture");
}

#[test]
fn temporary_directory_failure_is_reported() {
    const CHILD: &str = "CRON_CONFIG_FIXTURE_FAILURE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let error = load_case("".into(), "missing".into()).expect_err("missing temporary parent");
        assert!(!error.is_empty());
        return;
    }
    let root = tempfile::tempdir().expect("parent fixture directory");
    let missing = root.path().join("missing");
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args([
            "--exact",
            "temporary_directory_failure_is_reported",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("TMPDIR", &missing)
        .env("TMP", &missing)
        .env("TEMP", &missing)
        .output()
        .expect("run isolated fixture failure");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    root.close().expect("remove parent fixture");
}
