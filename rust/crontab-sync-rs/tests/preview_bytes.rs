use crontab_sync_rs::sync;
use std::fs;
use store_rs::store::Store;

#[test]
fn preview_preserves_command_bytes_before_filesystem_encoding() {
    let root = tempfile::tempdir().expect("fixture directory");
    let project = root.path().join("project");
    fs::create_dir(&project).expect("project directory");
    fs::write(project.join(".cronrc"), b"@daily echo safe\n").expect("cronrc");
    let store = Store::new(root.path().join("state/allowed.json")).expect("store");
    store.allow(&project).expect("authorize actual snapshot");
    let config = root.path().join("config.json");
    let preview = sync::preview_bytes(&store, b"raw\xff", &config).expect("preview");
    assert_eq!(preview.scheduled, 1);
    assert!(preview.skipped.is_empty());
    assert!(preview.block.windows(6).any(|bytes| bytes == b"'raw\xff'"));
    assert!(
        !preview
            .block
            .windows(3)
            .any(|bytes| bytes == b"\xef\xbf\xbd")
    );
    assert!(!config.exists());
    let error = sync::preview_bytes(&store, b"bad\0command", &config).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("paths must not contain line breaks or NUL")
    );
}
