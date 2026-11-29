// Native syscall diagnostics are exercised independently of a timing-dependent race.
#[test]
fn filesystem_error_bytes() {
    use super::*;
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("absent");
    let to = dir.path().join("destination");
    let error = fs::rename(&from, &to).unwrap_err();
    assert!(
        rename_at(&from, &to, error)
            .starts_with(format!("rename {} {}: ", from.display(), to.display()).as_bytes())
    );
    let error = filelock::Error::Os(io::Error::from_raw_os_error(9));
    assert!(!lock_error(error).is_empty());
}
