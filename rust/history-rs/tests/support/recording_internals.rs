use super::*;
use std::fs;

fn state(dir: PathBuf) -> State {
    State {
        run: Run {
            id: "20200101T000000.000000Z-test".into(),
            task_id: "task".into(),
            status: STATUS_RUNNING.into(),
            ..Run::default()
        },
        dir,
        lock: None,
        output: None,
        error: None,
        max_output: 0,
        written: 0,
        buffers: Default::default(),
    }
}
#[test]
fn exclusive_creation_and_partial_setup_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let mut rec = state(root.path().join("absent"));
    assert!(
        rec.open()
            .unwrap_err()
            .to_string()
            .starts_with("creating run lock:")
    );
    assert!(rec.close_files().is_empty());
    for target in [LOCK, OUTPUT, META] {
        let dir = root.path().join(target);
        fs::create_dir(&dir).unwrap();
        if target == META {
            fs::create_dir(dir.join(target)).unwrap();
        } else {
            fs::write(dir.join(target), b"existing").unwrap();
        }
        let mut rec = state(dir.clone());
        let err = rec.open().unwrap_err();
        assert!(err.to_string().contains(if target == META {
            "committing"
        } else if target == LOCK {
            "creating run lock"
        } else {
            "creating run output"
        }));
        assert!(rec.close_files().is_empty());
        let lock = platform::open(&dir.join(LOCK), platform::Open::Probe).unwrap();
        let lock = LockFile::from_file(lock, dir.join(LOCK));
        filelock::try_lock(&lock).unwrap();
    }
    let dir = root.path().join("encoding");
    fs::create_dir(&dir).unwrap();
    let mut rec = state(dir.clone());
    rec.open().unwrap();
    rec.run.started_at = Time::parse("9999-12-31T23:59:59Z")
        .unwrap()
        .add_nanos(1_000_000_000);
    let error = rec.close().unwrap_err().to_string();
    assert!(error.contains("encoding") && error.contains("year outside of range"));
    // Even encoding failure must release the recorder's lock.
    let lock = LockFile::from_file(
        platform::open(&dir.join(LOCK), platform::Open::Probe).unwrap(),
        dir.join(LOCK),
    );
    filelock::try_lock(&lock).unwrap();
}
#[test]
#[cfg(target_os = "linux")]
fn failed_capture_drains_and_persists_outcome() {
    for maximum in [0, 1] {
        let root = tempfile::tempdir().unwrap();
        let mut rec = state(root.path().into());
        rec.open().unwrap();
        rec.output.as_mut().unwrap().close().unwrap();
        rec.output = Some(LockFile::from_file(
            fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .unwrap(),
            "/dev/full",
        ));
        rec.max_output = maximum;
        let id = rec.run.id.clone();
        let recording = Recording {
            id,
            state: Arc::new(Mutex::new(rec)),
        };
        let mut writer = recording.stdout();
        let data = vec![b'x'; MAX_PARTIAL_LINE + 3];
        assert_eq!(writer.write(&data).unwrap(), data.len());
        assert_eq!(writer.write(b"still draining\n").unwrap(), 15);
        recording.warn("capture failed but task completed");
        let error = recording.finish(None).unwrap_err().to_string();
        assert!(error.contains("writing run output: write /dev/full: no space left on device"));
        let saved = Run::from_json(&fs::read(root.path().join(META)).unwrap()).unwrap();
        assert_eq!(saved.status, GoString::from(STATUS_SUCCEEDED));
        assert_eq!(saved.exit_code, Some(0));
        assert_eq!(saved.truncated, maximum == 1);
        assert_eq!(saved.warnings.len(), 1);
    }
}
