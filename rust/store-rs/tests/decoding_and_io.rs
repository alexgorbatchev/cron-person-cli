use std::fs;
use store_rs::store::Store;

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
    use std::os::unix::ffi::OsStringExt;
    let temp = tempfile::tempdir().unwrap();
    let path = temp
        .path()
        .join(std::ffi::OsString::from_vec(b"allowed-\xff.json".to_vec()));
    let prefix = [
        b"loading store from ".as_slice(),
        path.as_os_str().as_encoded_bytes(),
        b": ",
    ]
    .concat();
    fs::write(&path, b"{").unwrap();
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

    let dir = temp
        .path()
        .join(std::ffi::OsString::from_vec(b"project-\xff".to_vec()));
    fs::create_dir(&dir).unwrap();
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
