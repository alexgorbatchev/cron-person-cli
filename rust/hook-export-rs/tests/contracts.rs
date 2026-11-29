use hook_export_rs::export::{Error, Options, handle_hook_export};
#[cfg(unix)]
use std::path::Path;
use std::{
    error::Error as _,
    fs,
    io::{self, Write},
};
#[cfg(unix)]
#[path = "../../reference/path-fixture.rs"]
mod path_fixture;
use store_rs::store::Store;

// The stored filesystem diagnostics are a Linux recording, not cross-platform goldens.
#[cfg(all(feature = "bridge", target_os = "linux"))]
#[test]
fn original_recordings() {
    let cases = include_str!("../cases.jsonl");
    let known: serde_json::Value =
        serde_json::from_str(include_str!("../known-diffs.jsonl")).unwrap();
    for line in cases.lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        let input = c["args"][0].as_str().unwrap();
        let result = hook_export_rs::port::scenario(input.into());
        if input.contains(r#""no_file":true"#)
            && let Err(error) = &result
            && error.starts_with("no-file fixture blocked by ancestor ")
        {
            eprintln!("SKIP no-file case: {error}");
            continue;
        }
        let actual = match result {
            Ok(v) => serde_json::json!({"ok":v}),
            Err(e) => serde_json::json!({"error":e}),
        };
        let expected = if c["args"] == known["args"] {
            known["actual"].clone()
        } else if let Some(e) = c.get("error") {
            serde_json::json!({"error":e})
        } else {
            serde_json::json!({"ok":c["ok"]})
        };
        assert_eq!(actual, expected, "{input}");
    }
}

#[cfg(feature = "bridge")]
#[test]
fn reference_adapter_setup_failures() {
    for spec in [
        r#"{"start":"zz"}"#,
        r#"{"content":"zz"}"#,
        r#"{"start":"616c6c6f7765642e6a736f6e"}"#,
        r#"{"start":"616c6c6f7765642e6a736f6e2e6c6f636b"}"#,
        r#"{"start":"7761726e696e67","writer":"file"}"#,
        r#"{"path":"62616400"}"#,
        r#"{"approve":true,"entry":"directory"}"#,
        r#"{"entry":"missing","mutation":"remove"}"#,
    ] {
        assert!(
            hook_export_rs::port::scenario(spec.into()).is_err(),
            "{spec}"
        );
    }
}

struct RefusingWriter {
    bytes: Vec<u8>,
    fail: bool,
}
#[derive(Debug)]
struct WriterFailure;
impl std::fmt::Display for WriterFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("specific writer failure")
    }
}
impl std::error::Error for WriterFailure {}
impl Write for RefusingWriter {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(&b[..3]);
        if self.fail {
            Err(io::Error::other(WriterFailure))
        } else {
            Ok(3)
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("hook must not flush the sink")
    }
}

#[test]
fn actual_store_discovery_and_writer_contract() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join(".cronrc"), "@daily echo fence\n").unwrap();
    let dir = root.path().join("app");
    fs::create_dir_all(dir.join("deep/nested")).unwrap();
    fs::write(dir.join(".cronrc"), "@hourly echo task\n").unwrap();
    let st = Store::new(root.path().join("allowed.json")).unwrap();
    let home = root.path().as_os_str().as_encoded_bytes();
    for agent in [false, true] {
        let mut out = Vec::new();
        handle_hook_export(
            &st,
            &dir.join("deep/nested"),
            Options {
                agent,
                home: Some(home),
            },
            &mut out,
        )
        .unwrap();
        let expected = if agent {
            "WARN: unauthorized .cronrc at ~/app/.cronrc\n"
        } else {
            "[WARN] cron-person: unauthorized .cronrc detected at ~/app/.cronrc (run 'cron-person allow' to approve)\n"
        };
        let expected = expected.replace('/', std::path::MAIN_SEPARATOR_STR);
        assert_eq!(out, expected.as_bytes());
    }
    let mut fail = RefusingWriter {
        bytes: Vec::new(),
        fail: true,
    };
    let error = handle_hook_export(&st, &dir, Options::default(), &mut fail).unwrap_err();
    assert_eq!(fail.bytes, b"[WA");
    assert_eq!(error.error_bytes(), b"specific writer failure");
    assert_eq!(error.to_string(), "specific writer failure");
    assert_eq!(error.raw_os_error(), None);
    assert!(
        error
            .source()
            .unwrap()
            .downcast_ref::<io::Error>()
            .unwrap()
            .get_ref()
            .unwrap()
            .is::<WriterFailure>()
    );
    let mut short = RefusingWriter {
        bytes: Vec::new(),
        fail: false,
    };
    handle_hook_export(&st, &dir, Options::default(), &mut short).unwrap();
    assert_eq!(short.bytes, b"[WA");
    st.allow(&dir).unwrap();
    fail.bytes.clear();
    handle_hook_export(&st, &dir, Options::default(), &mut fail).unwrap();
    assert!(fail.bytes.is_empty());
    fs::write(dir.join(".cronrc"), "@daily echo changed\n").unwrap();
    let mut out = Vec::new();
    handle_hook_export(
        &st,
        &dir,
        Options {
            agent: true,
            home: Some(home),
        },
        &mut out,
    )
    .unwrap();
    assert_eq!(
        out,
        "WARN: modified .cronrc at ~/app/.cronrc\n"
            .replace('/', std::path::MAIN_SEPARATOR_STR)
            .as_bytes()
    );
    fs::write(st.path(), "not json").unwrap();
    let error = handle_hook_export(&st, &dir, Options::default(), &mut fail).unwrap_err();
    assert!(matches!(error, Error::Store(_)));
    assert!(error.source().is_some());
    assert_eq!(error.raw_os_error(), None);
    assert!(fail.bytes.is_empty());
}

#[cfg(unix)]
#[test]
fn raw_path_and_real_file_failure() {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join(".cronrc"), b"fence").unwrap();
    let dir = path_fixture::create(root.path(), b"raw-\xff\n", |path| fs::create_dir(path));
    fs::write(dir.join(".cronrc"), b"invalid cron\xff").unwrap();
    let st = Store::new(root.path().join("allowed.json")).unwrap();
    let options = Options {
        agent: true,
        home: Some(root.path().as_os_str().as_bytes()),
    };
    let mut out = Vec::new();
    handle_hook_export(&st, &dir, options, &mut out).unwrap();
    assert_eq!(
        out,
        [
            b"WARN: unauthorized .cronrc at ~/".as_slice(),
            dir.file_name().unwrap().as_bytes(),
            b"/.cronrc\n"
        ]
        .concat()
    );
    let mut file = fs::File::open(dir.join(".cronrc")).unwrap();
    let error = handle_hook_export(&st, &dir, options, &mut file).unwrap_err();
    assert!(matches!(error, Error::Writer(_)));
    assert_eq!(error.raw_os_error(), Some(9));
    assert_eq!(error.error_bytes(), b"bad file descriptor");
    assert!(
        error
            .source()
            .unwrap()
            .downcast_ref::<io::Error>()
            .is_some()
    );
    let state = dir.join("allowed.json");
    let st = Store::new(&state).unwrap();
    fs::write(&state, b"not json").unwrap();
    out.clear();
    let error = handle_hook_export(&st, &dir, options, &mut out).unwrap_err();
    assert!(matches!(error, Error::Store(_)));
    assert!(
        error.error_bytes().starts_with(
            &[
                b"loading store from ".as_slice(),
                state.as_os_str().as_bytes(),
                b": "
            ]
            .concat()
        )
    );
    assert!(out.is_empty());
}

#[test]
fn no_file_bypasses_broken_store_and_writer() {
    let root = tempfile::tempdir().unwrap();
    for p in root.path().ancestors().skip(1) {
        let candidate = p.join(".cronrc");
        if candidate.exists() {
            eprintln!(
                "SKIP no-file test: existing ancestor {}",
                candidate.display()
            );
            return;
        }
    }
    let st = Store::new(root.path().join("allowed.json")).unwrap();
    fs::write(st.path(), "invalid json").unwrap();
    let mut fail = RefusingWriter {
        bytes: Vec::new(),
        fail: true,
    };
    handle_hook_export(&st, root.path(), Options::default(), &mut fail).unwrap();
    assert!(fail.bytes.is_empty());
}

#[cfg(unix)]
#[test]
fn removed_cwd() {
    if std::env::var_os("HOOK_EXPORT_REMOVED_CWD").is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "removed_cwd", "--nocapture"])
            .env("HOOK_EXPORT_REMOVED_CWD", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let cwd = std::env::current_dir().unwrap();
    fs::write(root.path().join(".cronrc"), b"fence").unwrap();
    let st = Store::new(root.path().join("allowed.json")).unwrap();
    fs::write(st.path(), b"invalid").unwrap();
    let gone = root.path().join("gone");
    fs::create_dir(&gone).unwrap();
    std::env::set_current_dir(&gone).unwrap();
    fs::remove_dir(&gone).unwrap();
    let mut out = Vec::new();
    let result = handle_hook_export(&st, Path::new("."), Options::default(), &mut out);
    std::env::set_current_dir(cwd).unwrap();
    let error = result.unwrap_err();
    #[cfg(target_os = "macos")]
    {
        // Go's Darwin getcwd retains the removed directory, so discovery reaches
        // the authorization store. Its JSON diagnostics use the approved library policy.
        assert!(matches!(error, Error::Store(_)));
        assert_eq!(error.raw_os_error(), None);
        assert!(error.error_bytes().starts_with(b"loading store from "));
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert!(matches!(error, Error::Discovery(_)));
        assert!(error.source().is_some());
        assert_eq!(error.raw_os_error(), Some(2));
        assert_eq!(error.error_bytes(), b"getwd: no such file or directory");
    }
    assert!(out.is_empty());
}
