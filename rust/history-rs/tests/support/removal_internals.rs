use super::*;
#[test]
fn removal_keeps_symlink_targets_and_handles_large_directories() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("large");
    fs::create_dir(&dir).unwrap();
    for i in 0..1030 {
        fs::write(dir.join(format!("file{i}")), b"x").unwrap();
    }
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"x").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    remove_all(&dir).unwrap();
    assert!(outside.join("keep").exists());
    assert!(!dir.exists());
    assert!(remove_all(Path::new("")).is_ok());
    assert!(
        remove_all(Path::new("."))
            .unwrap_err()
            .to_string()
            .starts_with("RemoveAll .:")
    );
    remove_all(&root.path().join("missing")).unwrap();
    assert!(name(Path::new(std::ffi::OsStr::new("bad\0name"))).is_err());
    let file = fs::File::open(root.path()).unwrap();
    assert!(
        from(
            file.as_raw_fd(),
            Path::new("bad\0name"),
            Path::new("bad\0name")
        )
        .is_err()
    );
}
