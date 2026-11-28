use super::*;

#[test]
fn execution_uses_the_authorized_snapshot_after_file_replacement() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join(".cronrc");
    std::fs::write(&path, b"SHELL=/bin/sh\nVALUE=authorized\n@daily true\n").unwrap();
    let store = Store::new(root.path().join("allowed.json")).unwrap();
    store.allow(root.path()).unwrap();
    let inspected = store.inspect(root.path()).unwrap();
    std::fs::write(
        &path,
        b"SHELL=/missing-shell\nVALUE=replaced\n@daily true\n",
    )
    .unwrap();
    let runner = Runner::new(&store);
    let out = Arc::new(Mutex::new(Vec::new()));
    let mut opts = ExecOptions::new(root.path(), "printf '%s' \"$VALUE\"");
    opts.stdout = Some(out.clone());
    let mut command = runner
        .command_from_snapshot(root.path(), &opts, inspected.snapshot.as_deref().unwrap())
        .unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run_group(
            &Context::default(),
            &mut command,
            &mut opts,
            None,
            DEFAULT_GRACE,
        ))
        .unwrap();
    assert_eq!(&*out.lock().unwrap(), b"authorized");
    assert_eq!(
        store.inspect(root.path()).unwrap().status,
        DirStatus::Changed
    );
}
