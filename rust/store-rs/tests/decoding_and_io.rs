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
