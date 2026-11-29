use std::fs;
use store_rs::store::Store;
#[cfg(unix)]
#[path = "../../reference/path-fixture.rs"]
mod path_fixture;

#[test]
#[cfg(windows)]
fn readonly_destination_refuses_commit_without_losing_authorization() {
    let root = tempfile::tempdir().expect("store fixture");
    let project = root.path().join("project");
    fs::create_dir(&project).expect("project directory");
    fs::write(project.join(".cronrc"), b"@daily true\n").expect("cronrc");
    let state = root.path().join("allowed.json");
    let store = Store::new(&state).expect("new store");
    let approved = store.allow(&project).expect("initial authorization");
    let original = fs::read(&state).expect("persisted authorization");
    let permissions = fs::metadata(&state).expect("store metadata").permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&state, readonly).expect("readonly destination");

    // Restore permissions before checking results so failures remain removable.
    let denied = store.deny(&project);
    let retained_bytes = fs::read(&state);
    let retained_records = store.list();
    let entries = fs::read_dir(root.path()).and_then(|entries| {
        entries
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()
    });
    fs::set_permissions(&state, permissions).expect("restore destination permissions");

    let error = denied.expect_err("readonly replacement must be refused");
    let diagnostic = error.error_bytes();
    assert!(diagnostic.starts_with(b"committing store file: rename "));
    let access_denied =
        filelock_rs::filelock::Error::Os(std::io::Error::from_raw_os_error(5)).error_bytes();
    assert!(diagnostic.ends_with(&[b": ".as_slice(), &access_denied].concat()));
    assert_eq!(retained_bytes.expect("retained store"), original);
    assert_eq!(
        retained_records.expect("retained records"),
        vec![approved.clone()]
    );
    assert_eq!(
        Store::new(&state)
            .expect("reopened store")
            .get(&project)
            .expect("reopened record"),
        Some(approved)
    );
    assert!(
        entries.expect("store directory").iter().all(|name| {
            !name.to_string_lossy().starts_with("allowed.json.")
                || !name.to_string_lossy().ends_with(".tmp")
        }),
        "failed commit must remove its staging file"
    );
    store.deny(&project).expect("writable replacement succeeds");
    assert_eq!(fs::read(&state).expect("committed denial"), b"[]");
    assert!(store.list().expect("updated records").is_empty());
}

#[test]
#[cfg(windows)]
fn replacement_keeps_long_unicode_and_verbatim_store_paths_working() {
    use std::{os::windows::ffi::OsStrExt, path::PathBuf};

    let root = tempfile::tempdir().expect("long path fixture");
    let mut directory = root.path().to_owned();
    while directory.as_os_str().encode_wide().count() < 270 {
        directory.push("authorization-é-directory");
    }
    fs::create_dir_all(&directory).expect("long directory");
    fs::write(directory.join(".cronrc"), b"@daily true\n").expect("long cronrc");
    let verbatim = fs::canonicalize(&directory).expect("verbatim long directory");
    for (directory, name) in [(&directory, "plain.json"), (&verbatim, "verbatim.json")] {
        let state: PathBuf = directory.join(name);
        let store = Store::new(&state).expect("long store");
        let approved = store.allow(directory).expect("long authorization");
        assert_eq!(store.get(directory).expect("long record"), Some(approved));
        store.deny(directory).expect("long replacement");
        assert_eq!(fs::read(&state).expect("long committed denial"), b"[]");
    }
}

#[test]
fn load_io_failures_and_wrong_record_types() {
    let temp = tempfile::tempdir().unwrap();
    let error = Store::new(temp.path()).err().unwrap();
    assert!(error.to_string().contains("read "));
    let path = temp.path().join("state.json");
    for data in [b"[1]".as_slice(), b"[true]", b"[\"str\"]"] {
        fs::write(&path, data).unwrap();
        let error = Store::new(&path).err().unwrap();
        assert!(error.to_string().contains("authorization record or null"));
    }
}

#[test]
#[cfg(unix)]
fn native_error_context_preserves_filename_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let path = path_fixture::create(temp.path(), b"allowed-\xff.json", |path| {
        fs::write(path, b"{")
    });
    let prefix = [
        b"loading store from ".as_slice(),
        path.as_os_str().as_encoded_bytes(),
        b": ",
    ]
    .concat();
    let error = Store::new(&path).err().unwrap();
    assert!(error.error_bytes().starts_with(&prefix));
    fs::write(&path, b"[]").unwrap();
    let store = Store::new(&path).unwrap();
    fs::write(&path, b"{").unwrap();
    assert!(store.list().unwrap_err().error_bytes().starts_with(&prefix));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let error = store.deny(temp.path()).unwrap_err().error_bytes();
    assert!(error.starts_with(b"committing store file: rename "));
    assert!(
        error
            .windows(path.as_os_str().as_encoded_bytes().len())
            .any(|b| b == path.as_os_str().as_encoded_bytes())
    );
    assert!(!error.windows(3).any(|b| b == b"\xef\xbf\xbd"));

    let dir = path_fixture::create(temp.path(), b"project-\xff", |path| fs::create_dir(path));
    let store = Store::new(temp.path().join("other.json")).unwrap();
    let cronrc = dir.join(".cronrc");
    let expected = [
        b"validating .cronrc in ".as_slice(),
        dir.as_os_str().as_encoded_bytes(),
        b": reading cronrc file ",
        cronrc.as_os_str().as_encoded_bytes(),
        b": open ",
        cronrc.as_os_str().as_encoded_bytes(),
        b": no such file or directory",
    ]
    .concat();
    let error = store.allow(&dir).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ENOENT));
    assert!(std::error::Error::source(&error).is_some());
    assert_eq!(error.error_bytes(), expected);
}

#[test]
#[cfg(unix)]
fn directory_creation_permission_failure_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let st = Store::new(temp.path().join("missing/allowed.json")).unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = st.deny(temp.path().join("p"));
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    // SAFETY: geteuid takes no pointers and changes no process state.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    assert!(
        result
            .unwrap_err()
            .to_string()
            .starts_with("creating state directory: mkdir")
    );
}
