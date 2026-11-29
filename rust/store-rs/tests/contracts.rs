use std::{error::Error as _, fs, path::Path};
#[cfg(feature = "bridge")]
use std::{
    io::Write,
    process::{Command, Stdio},
};
use store_rs::store::{self, DirStatus, Store, Time};

fn seed(path: &Path, dirs: &[&Path], bytes: &[u8]) {
    let records: Vec<_> = dirs
        .iter()
        .map(|dir| {
            serde_json::json!({
                "dir":dir, "path":dir.join(".cronrc"), "hash":store::compute_hash(bytes),
                "allowed_at":"2026-11-25T01:02:03.123456789Z"
            })
        })
        .collect();
    fs::write(path, serde_json::to_vec(&records).unwrap()).unwrap();
}

#[test]
fn exact_key_identity_copy_and_inspection() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("p");
    fs::create_dir(&project).unwrap();
    let bytes = b"\xff\0@daily true\r\n";
    fs::write(project.join(".cronrc"), bytes).unwrap();
    let state = temp.path().join("allowed.json");
    let dotted = format!("{}/./p", temp.path().display());
    let trailing = format!("{}/", project.display());
    seed(
        &state,
        &[&project, Path::new(&dotted), Path::new(&trailing)],
        bytes,
    );
    let st = Store::new(&state).unwrap();
    assert_eq!(st.path(), state);
    assert_eq!(st.list().unwrap().len(), 3);
    let inspected = st.inspect_all().unwrap();
    assert!(
        inspected
            .iter()
            .all(|i| i.error.is_none() && i.status == Some(DirStatus::Allowed))
    );
    let mut rec = st.get(&project).unwrap().unwrap();
    assert_eq!(rec.allowed_at.as_str(), "2026-11-25T01:02:03.123456789Z");
    rec.hash.clear();
    assert!(!st.get(&project).unwrap().unwrap().hash.is_empty());
    let in_ = st.inspect(&project).unwrap();
    assert_eq!(in_.snapshot.unwrap(), bytes);
    assert_eq!(st.status(&project).unwrap().0, DirStatus::Allowed);
    st.deny(&project).unwrap();
    assert!(st.list().unwrap().is_empty());
    assert_eq!(fs::read(&state).unwrap(), b"[]");
    assert_eq!(
        st.inspect(&project).unwrap().status,
        DirStatus::Unauthorized
    );
    seed(&state, &[Path::new(&trailing)], bytes);
    assert_eq!(
        st.inspect_all().unwrap()[0].status,
        Some(DirStatus::Unauthorized)
    );
    fs::remove_file(project.join(".cronrc")).unwrap();
    assert_eq!(
        st.inspect(&project).unwrap().status,
        DirStatus::MissingCronrc
    );
    seed(&state, &[&project], bytes);
    assert_eq!(st.inspect(&project).unwrap().status, DirStatus::Orphan);
    fs::write(project.join(".cronrc"), b"changed").unwrap();
    assert_eq!(st.inspect(&project).unwrap().status, DirStatus::Changed);
}

#[test]
fn snapshots_limits_special_files_and_error_precedence() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("p");
    fs::create_dir(&project).unwrap();
    let state = temp.path().join("allowed.json");
    let st = Store::new(&state).unwrap();
    let cronrc = project.join(".cronrc");
    fs::write(&cronrc, vec![0xff; 1 << 20]).unwrap();
    assert_eq!(
        st.inspect(&project).unwrap().snapshot.unwrap().len(),
        1 << 20
    );
    fs::write(&cronrc, vec![0; (1 << 20) + 1]).unwrap();
    assert_eq!(
        st.inspect(&project).unwrap_err().to_string(),
        "checking .cronrc: larger than 1048576 bytes"
    );
    fs::write(&state, b"{").unwrap();
    assert!(
        st.inspect(&project)
            .unwrap_err()
            .to_string()
            .starts_with("loading store from")
    );
    fs::remove_file(&state).unwrap();
    fs::remove_file(&cronrc).unwrap();
    fs::create_dir(&cronrc).unwrap();
    assert_eq!(
        st.inspect(&project).unwrap().status,
        DirStatus::MissingCronrc
    );
    fs::remove_dir(&cronrc).unwrap();
    #[cfg(unix)]
    {
        use std::{
            ffi::CString,
            os::unix::{fs::symlink, net::UnixListener},
        };
        symlink(".cronrc", &cronrc).unwrap();
        let e = st.inspect(&project).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::ELOOP));
        assert!(e.source().is_some());
        assert!(e.error_bytes().starts_with(b"checking .cronrc: open"));
        fs::remove_file(&cronrc).unwrap();
        let listener = UnixListener::bind(&cronrc).unwrap();
        assert_eq!(
            st.inspect(&project).unwrap().status,
            DirStatus::MissingCronrc
        );
        drop(listener);
        fs::remove_file(&cronrc).unwrap();
        let name = CString::new(cronrc.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: valid NUL-terminated path, no retained pointer; fixture owned here.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert_eq!(
            st.inspect(&project).unwrap().status,
            DirStatus::MissingCronrc
        );
        fs::remove_file(&cronrc).unwrap();
        fs::write(project.join("target"), b"raw").unwrap();
        symlink("target", &cronrc).unwrap();
        assert_eq!(st.inspect(&project).unwrap().snapshot.unwrap(), b"raw");
    }
    assert_eq!(
        store::sync_dir(&temp.path().join("absent")).is_err(),
        cfg!(unix)
    );
    assert_eq!(Time::default().as_str(), "0001-01-01T00:00:00Z");
    assert_eq!(
        Time::parse("2026-11-25T01:02:03.120000000+02:30")
            .unwrap()
            .as_str(),
        "2026-11-25T01:02:03.12+02:30"
    );
    let e = Time::parse("bad").unwrap_err();
    assert!(e.source().is_none());
    assert!(e.raw_os_error().is_none());
}

#[test]
fn inspection_errors_remain_attached_and_stale_files_are_selective() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("allowed.json");
    let project = temp.path().join("p");
    fs::create_dir(&project).unwrap();
    fs::write(project.join(".cronrc"), vec![0; (1 << 20) + 1]).unwrap();
    seed(&state, &[&project], b"raw");
    let st = Store::new(&state).unwrap();
    let all = st.inspect_all().unwrap();
    assert_eq!(all.len(), 1);
    assert!(all[0].error.is_some());
    assert!(all[0].status.is_none());
    for name in [
        "allowed.json.1.tmp",
        "allowed.json.2.tmp",
        "allowed.json.abc.tmp",
        "allowed.json..tmp",
        "allowed.json.tmp",
        "other.1.tmp",
    ] {
        fs::write(temp.path().join(name), b"unowned").unwrap();
    }
    fs::create_dir(temp.path().join("allowed.json.3.tmp")).unwrap();
    fs::create_dir(temp.path().join("allowed.json.4.tmp")).unwrap();
    fs::write(temp.path().join("allowed.json.4.tmp/keep"), b"unowned").unwrap();
    st.deny(&project).unwrap();
    for name in [
        "allowed.json.1.tmp",
        "allowed.json.2.tmp",
        "allowed.json.3.tmp",
    ] {
        assert!(!temp.path().join(name).exists());
    }
    for name in [
        "allowed.json.abc.tmp",
        "allowed.json..tmp",
        "allowed.json.tmp",
        "other.1.tmp",
        "allowed.json.4.tmp/keep",
    ] {
        assert!(temp.path().join(name).exists());
    }
    assert_eq!(store::absolute(&project.join("../p/./")).unwrap(), project);
}

#[test]
fn approval_hashes_raw_bytes_and_scheduling_parses_the_approved_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    fs::create_dir(&project).unwrap();
    let raw = b"@daily printf '\xff'\r\n";
    let cronrc = project.join(".cronrc");
    fs::write(&cronrc, raw).unwrap();
    let state = temp.path().join("allowed.json");
    let st = Store::new(&state).unwrap();
    let approved = st.allow(&project).unwrap();
    assert_eq!(approved.hash, store::compute_hash(raw));
    assert_eq!(
        Time::parse(approved.allowed_at.as_str()).unwrap(),
        approved.allowed_at
    );
    let (ready, skipped) = st.schedulable().unwrap();
    assert!(skipped.is_empty());
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].record, approved);
    assert_eq!(ready[0].file.tasks[0].command, b"printf '\xff'");
    assert_eq!(
        ready[0].file.hash,
        store::compute_hash(b"@daily printf '\xff'")
    );
    fs::write(&cronrc, b"@hourly changed\n").unwrap();
    let (ready, skipped) = st.schedulable().unwrap();
    assert!(ready.is_empty());
    assert_eq!(skipped[0].status, DirStatus::Changed);
    assert_eq!(skipped[0].status.as_str(), "changed");
    assert_eq!(skipped[0].record.hash, approved.hash);
    assert!(temp.path().join("allowed.json.lock").is_file());
    fs::remove_file(temp.path().join("allowed.json.lock")).unwrap();
    fs::create_dir(temp.path().join("allowed.json.lock")).unwrap();
    let error = st.deny(&project).unwrap_err();
    assert!(error.source().is_some());
    #[cfg(unix)]
    assert_eq!(error.raw_os_error(), Some(libc::EISDIR));
    assert!(
        error
            .error_bytes()
            .starts_with(b"locking store file: open ")
    );
    assert_eq!(st.get(&project).unwrap().unwrap(), approved);
}

#[test]
#[cfg(feature = "bridge")]
fn data_scenarios_exercise_actual_core_without_changing_original_goldens() {
    for line in include_str!("../cases.jsonl").lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_store-probe"))
            .arg("scenario")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(case["args"][0].as_str().unwrap().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        if let Some(error) = case["error"].as_str() {
            assert!(!output.status.success());
            assert_eq!(String::from_utf8(output.stderr).unwrap().trim_end(), error);
            continue;
        }
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let _: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    }
    assert!(store_rs::port::scenario("invalid".into()).is_err());
    let first: serde_json::Value = serde_json::from_str(
        include_str!("../../reference/store-inputs.jsonl")
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    let result = store_rs::port::scenario(first["args"][0].as_str().unwrap().to_owned()).unwrap();
    assert!(result.contains("default"));
    #[cfg(target_os = "linux")]
    {
        let scenario = serde_json::json!({"path":"$ROOT/allowed.json","steps":[
            {"op":"text","path":"$ROOT/allowed.json","data":"[{\"dir\":\"relative\"}]","mode":384},
            {"op":"new","path":"","data":"","mode":0},
            {"op":"mkdir","path":"removed","data":"","mode":448},
            {"op":"chdir","path":"removed","data":"","mode":0},
            {"op":"remove","path":"$ROOT/removed","data":"","mode":0},
            {"op":"all","path":"","data":"","mode":0}
        ]});
        let mut child = Command::new(env!("CARGO_BIN_EXE_store-probe"))
            .arg("scenario")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(scenario.to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let result: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            result.last().unwrap()["value"][0]["error"]
                .as_str()
                .unwrap()
                .starts_with("resolving path: getwd")
        );
    }
    #[cfg(unix)]
    {
        let scenario = serde_json::json!({"path":"","steps":[
            {"op":"env","path":"XDG_STATE_HOME","data":"","mode":0},
            {"op":"env","path":"HOME","data":"../home/../user","mode":0},
            {"op":"default","path":"","data":"","mode":0},
            {"op":"new","path":"","data":"","mode":0},
            {"op":"mkdir","path":"state/allowed.json","data":"","mode":448},
            {"op":"new","path":"","data":"","mode":0},
            {"op":"list","path":"","data":"","mode":0}
        ]});
        let mut child = Command::new(env!("CARGO_BIN_EXE_store-probe"))
            .arg("scenario")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(scenario.to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let result: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result[2]["value"],
            "../user/.local/state/cron-person/allowed.json"
        );
        assert!(result[5]["error"].is_string());
        assert_eq!(result[6]["error"], "scenario has no store");
    }
}
