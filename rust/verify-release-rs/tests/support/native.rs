use super::*;

#[test]
fn bounded_native_reads_close_files_on_success_and_failure() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("binary");
    let error = read_native(&path).unwrap_err();
    assert_eq!(
        error,
        compat::path_error("open", &path, &File::open(&path).unwrap_err())
    );
    std::fs::write(&path, b"native bytes").unwrap();
    assert_eq!(read_native(&path).unwrap(), b"native bytes");
    let file = File::options().write(true).open(&path).unwrap();
    file.set_len(LIMIT as u64 + 1).unwrap();
    drop(file);
    assert_eq!(
        read_native(&path).unwrap_err(),
        "native executable exceeds the 256 MiB inspection limit"
    );
    // Removal also proves the failed read relinquished its Windows file handle.
    std::fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    {
        let error = read_native(fixture.path()).unwrap_err();
        assert!(error.as_bytes().starts_with(b"read "));
    }
}
