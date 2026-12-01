#![cfg(windows)]
#[path = "support/probe_path.rs"]
mod probe_path;

use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

struct ProbeFixture {
    child: Option<Child>,
    root: Option<tempfile::TempDir>,
}

fn wait(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "store probe timeout",
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[expect(
    clippy::permissions_set_readonly_false,
    reason = "This Windows-only helper clears FILE_ATTRIBUTE_READONLY for owned fixture cleanup."
)]
fn make_removable(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            make_removable(&entry?.path())?;
        }
    }
    let mut permissions = metadata.permissions();
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)
}

impl ProbeFixture {
    fn cleanup(&mut self) -> io::Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait()?.is_none() {
                if let Err(error) = child.kill()
                    && child.try_wait()?.is_none()
                {
                    return Err(error);
                }
                wait(child, Duration::from_secs(5))?;
            }
            self.child = None;
        }
        if let Some(root) = self.root.as_ref() {
            make_removable(root.path())?;
        }
        if let Some(root) = self.root.take() {
            root.close()?;
        }
        Ok(())
    }
}

impl Drop for ProbeFixture {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            let retained = self.root.take().map(tempfile::TempDir::keep);
            let message = format!("store probe cleanup: {error}; retained {retained:?}");
            if thread::panicking() {
                eprintln!("{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

fn step(op: &str, path: &str, data: &str, mode: u32) -> Value {
    json!({"op":op,"path":path,"data":data,"mode":mode})
}

fn scenario(steps: Vec<Value>) -> Vec<Value> {
    inspected_scenario(steps, |_| {})
}

fn inspected_scenario(steps: Vec<Value>, inspect: impl FnOnce(&Path)) -> Vec<Value> {
    let mut fixture = ProbeFixture {
        child: None,
        root: Some(tempfile::tempdir().expect("probe fixture")),
    };
    let root = fixture.root.as_ref().expect("fixture root").path();
    let input = root.join("input.json");
    let output = root.join("output.json");
    let errors = root.join("stderr.txt");
    fs::write(
        &input,
        serde_json::to_vec(&json!({"path":"", "steps":steps})).expect("scenario JSON"),
    )
    .expect("scenario input");
    fixture.child = Some(
        Command::new(probe_path::probe())
            .arg("scenario")
            // The dedicated probe creates its system-temp child here, so this
            // fixture also owns cleanup if the probe fails before its own Drop.
            .env("TMP", root)
            .env("TEMP", root)
            .stdin(fs::File::open(input).expect("probe input"))
            .stdout(Stdio::from(
                fs::File::create(&output).expect("probe stdout"),
            ))
            .stderr(Stdio::from(
                fs::File::create(&errors).expect("probe stderr"),
            ))
            .spawn()
            .expect("start actual store probe"),
    );
    let status = wait(
        fixture.child.as_mut().expect("probe child"),
        Duration::from_secs(10),
    )
    .expect("bounded probe exit");
    let output = fs::read(output).expect("probe output");
    let errors = fs::read(errors).expect("probe diagnostics");
    inspect(root);
    fixture.cleanup().expect("probe child and fixture cleanup");
    assert!(status.success(), "probe failed: {status}; {errors:?}");
    assert!(
        errors.is_empty(),
        "unexpected probe diagnostics: {errors:?}"
    );
    serde_json::from_slice(&output).expect("scenario results")
}

fn successful(results: &[Value]) {
    for result in results {
        assert!(
            result["error"].is_null(),
            "unexpected scenario error: {result}"
        );
    }
}

#[test]
fn explicit_chmod_uses_owner_write_and_creation_zero_remains_writable() {
    let results = scenario(vec![
        step("text", "$ROOT/file", "original", 0),
        step("disk", "$ROOT/file", "", 0),
        step("chmod", "$ROOT/file", "", 0),
        step("disk", "$ROOT/file", "", 0),
        step("chmod", "$ROOT/file", "", 0o022),
        step("disk", "$ROOT/file", "", 0),
        step("chmod", "$ROOT/file", "", 0o200),
        step("disk", "$ROOT/file", "", 0),
    ]);
    successful(&results);
    for (index, mode) in [(1, 0o666), (3, 0o444), (5, 0o444), (7, 0o666)] {
        assert_eq!(results[index]["value"]["mode"], mode);
        assert_eq!(results[index]["value"]["bytes"], "original");
    }
}

#[test]
fn creation_modes_do_not_change_existing_files_and_directory_modes_are_ignored() {
    // Leave this directory in the outer, invocation-owned temp directory so
    // its actual attributes remain observable after the probe cleans its root.
    let results = inspected_scenario(
        vec![
            step("mkdir", "$ROOT/../parent", "", 0o444),
            step(
                "text",
                "$ROOT/../parent/readonly",
                "created readonly",
                0o444,
            ),
            step("disk", "$ROOT/../parent/readonly", "", 0),
            step("chmod", "$ROOT/../parent/readonly", "", 0o600),
            step("text", "$ROOT/../parent/readonly", "short", 0o444),
            step("disk", "$ROOT/../parent/readonly", "", 0),
            step(
                "text",
                "$ROOT/../parent/other-write",
                "owner bit absent",
                0o022,
            ),
            step("disk", "$ROOT/../parent/other-write", "", 0),
            step("chmod", "$ROOT/../parent/other-write", "", 0o600),
        ],
        |root| {
            assert!(
                !fs::metadata(root.join("parent"))
                    .expect("actual directory attributes")
                    .permissions()
                    .readonly(),
                "Windows mkdir must ignore the supplied Unix mode"
            );
        },
    );
    successful(&results);
    assert_eq!(
        results[2]["value"],
        json!({"bytes":"created readonly","mode":0o444})
    );
    assert_eq!(results[5]["value"], json!({"bytes":"short","mode":0o666}));
    assert_eq!(
        results[7]["value"],
        json!({"bytes":"owner bit absent","mode":0o444})
    );
}

#[test]
fn readonly_fixture_refuses_store_commit_and_retains_authorization() {
    let results = scenario(vec![
        step("mkdir", "$ROOT/project", "", 0o700),
        step("text", "$ROOT/project/.cronrc", "@daily true\n", 0),
        step("new", "", "", 0),
        step("allow", "$ROOT/project", "", 0),
        step("disk", "$ROOT/state/allowed.json", "", 0),
        step("chmod", "$ROOT/state/allowed.json", "", 0),
        step("deny", "$ROOT/project", "", 0),
        step("list", "", "", 0),
        step("disk", "$ROOT/state/allowed.json", "", 0),
        step("entries", "$ROOT/state", "", 0),
        step("chmod", "$ROOT/state/allowed.json", "", 0o600),
        step("deny", "$ROOT/project", "", 0),
        step("list", "", "", 0),
        step("disk", "$ROOT/state/allowed.json", "", 0),
        step("chmod", "$ROOT/absent", "", 0),
    ]);
    for (index, result) in results.iter().enumerate() {
        if ![6, 14].contains(&index) {
            assert!(result["error"].is_null(), "step {index}: {result}");
        }
    }
    let diagnostic = results[6]["error"].as_str().expect("readonly commit error");
    let denied = filelock_rs::filelock::Error::Os(io::Error::from_raw_os_error(5)).to_string();
    assert!(diagnostic.starts_with("committing store file: rename "));
    assert!(diagnostic.ends_with(&format!(": {denied}")));
    assert_eq!(results[7]["value"], json!([results[3]["value"].clone()]));
    assert_eq!(results[8]["value"]["bytes"], results[4]["value"]["bytes"]);
    assert_eq!(results[8]["value"]["mode"], 0o444);
    assert_eq!(
        results[9]["value"],
        json!(["allowed.json", "allowed.json.lock"])
    );
    assert_eq!(results[12]["value"], json!([]));
    assert_eq!(results[13]["value"]["bytes"], "[]");
    let missing = filelock_rs::filelock::Error::Os(io::Error::from_raw_os_error(2)).to_string();
    assert_eq!(
        results[14]["error"],
        format!("chmod $ROOT/absent: {missing}")
    );
}
