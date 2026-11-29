use super::*;
#[test]
#[cfg(unix)]
fn rename_directory_destination_preserves_go_error_precedence() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("meta.json");
    fs::create_dir(&destination).unwrap();
    assert_eq!(
        replace(&source, &destination).unwrap_err().error_bytes(),
        rename_error(
            io::Error::from_raw_os_error(libc::ENOENT),
            &source,
            &destination
        )
        .error_bytes()
    );
    fs::write(&source, b"pending").unwrap();
    let expected = rename_error(
        io::Error::from_raw_os_error(libc::EEXIST),
        &source,
        &destination,
    );
    assert_eq!(
        replace(&source, &destination).unwrap_err().error_bytes(),
        expected.error_bytes()
    );
    assert_eq!(fs::read(&source).unwrap(), b"pending");
    let same = rename_error(
        io::Error::from_raw_os_error(libc::EEXIST),
        &destination,
        &destination,
    );
    assert_eq!(
        replace(&destination, &destination)
            .unwrap_err()
            .error_bytes(),
        same.error_bytes()
    );
    let committed = write_json(&destination, b"{}").unwrap_err();
    assert!(committed.error_bytes().ends_with(b": file exists"));
    assert_eq!(
        fs::read_dir(root.path()).unwrap().count(),
        2,
        "failed commit must remove its temporary"
    );
    fs::remove_dir(&destination).unwrap();
    fs::write(&destination, b"previous").unwrap();
    replace(&source, &destination).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"pending");
    assert!(!source.exists());
}
#[test]
fn filesystem_failures_and_owned_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("nested");
    mkdir_all(&dir).unwrap();
    mkdir_all(&dir).unwrap();
    let file = dir.join("file");
    fs::write(&file, b"bytes").unwrap();
    assert!(
        mkdir_all(&file.join("deeper"))
            .unwrap_err()
            .to_string()
            .contains(if cfg!(windows) {
                "cannot find the path"
            } else {
                "not a directory"
            })
    );
    assert_eq!(read_json(&file).unwrap(), b"bytes");
    assert!(read_json(&dir).unwrap_err().to_string().contains("reading"));
    #[cfg(unix)]
    {
        let mut reader = read_output(&dir).unwrap();
        assert!(
            Error::from_io(reader.read(&mut [0; 8]).unwrap_err())
                .to_string()
                .contains("read")
        );
    }
    #[cfg(windows)]
    assert!(
        read_output(&dir)
            .err()
            .unwrap()
            .error_bytes()
            .ends_with(b"Access is denied.")
    );
    assert!(
        write_json(&dir.join("absent/meta.json"), b"{}")
            .unwrap_err()
            .is_missing()
    );
    assert!(
        write_json(&dir, b"{}")
            .unwrap_err()
            .to_string()
            .contains("committing")
    );
    assert_eq!(
        fs::read_dir(root.path()).unwrap().count(),
        1,
        "failed rename must remove its temporary"
    );
    assert!(dir_size(&file).is_err());
    assert_eq!(dir_size(&dir).unwrap(), 5);
    remove_all(&file).unwrap();
    remove_all(&file).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&dir, root.path().join("link")).unwrap();
        remove_all(&root.path().join("link")).unwrap();
        assert!(dir.exists());
    }
    remove_all(&dir).unwrap();
    assert!(!dir.exists());
    #[cfg(unix)]
    if !unsafe_is_root() {
        use std::os::unix::fs::PermissionsExt;
        let denied = root.path().join("denied");
        fs::create_dir(&denied).unwrap();
        fs::write(denied.join("file"), b"x").unwrap();
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o0)).unwrap();
        let errors = (
            dir_size(&denied),
            write_json(&denied.join("meta.json"), b"{}"),
            remove_all(&denied.join("file")),
            remove_all(&denied),
        );
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(errors.0.is_err() && errors.1.is_err() && errors.2.is_err() && errors.3.is_err());
    }
}
#[cfg(unix)]
fn unsafe_is_root() -> bool {
    // SAFETY: geteuid takes no pointers and has no preconditions.
    unsafe { libc::geteuid() == 0 }
}
