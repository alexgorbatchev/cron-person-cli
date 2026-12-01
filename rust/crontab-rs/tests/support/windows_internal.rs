use super::*;
use std::{
    os::windows::{ffi::OsStringExt, io::AsHandle},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn utf16_environment_keeps_surrogates_and_sorts_deduplicated_keys() {
    let value = OsString::from_wide(&[0xd800, b'x' as u16]);
    let environment = BTreeMap::from([
        ("Z".into(), value.clone()),
        ("PATH".into(), "old".into()),
        ("path".into(), "new".into()),
        ("SYSTEMROOT".into(), "C:\\Windows".into()),
    ]);
    let block = environment_block(&environment).expect("environment block");
    assert!(block.ends_with(&[0, 0]));
    let entries: Vec<_> = block
        .split(|&unit| unit == 0)
        .filter(|entry| !entry.is_empty())
        .collect();
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries[0],
        OsStr::new("path=new").encode_wide().collect::<Vec<_>>()
    );
    assert_eq!(&entries[2][2..], value.encode_wide().collect::<Vec<_>>());
    assert_eq!(
        wide(&value).expect("unpaired surrogate"),
        [0xd800, b'x' as u16, 0]
    );
    let mut invalid = environment;
    invalid.insert("invalid".into(), OsString::from_wide(&[b'a' as u16, 0]));
    assert_eq!(
        environment_block(&invalid)
            .expect_err("NUL rejected")
            .raw_os_error(),
        Some(87)
    );
}

struct Fixture {
    child: std::process::Child,
    root: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("child fixture");
        let child = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", "windows::tests::process_fixture", "--nocapture"])
            .env("CRON_PERSON_WINDOWS_PROCESS_FIXTURE", root.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("native process fixture");
        let mut fixture = Self { child, root };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !fixture.root.path().join("ready").exists() {
            assert!(
                fixture.child.try_wait().expect("child state").is_none(),
                "fixture exited before ready"
            );
            assert!(Instant::now() < deadline, "fixture readiness deadline");
            thread::sleep(Duration::from_millis(10));
        }
        fixture
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        match self.child.try_wait() {
            Ok(None) => {
                self.child.kill().expect("stop child fixture");
            }
            Ok(Some(_)) => {}
            Err(error) => {
                if !thread::panicking() {
                    panic!("child fixture state: {error}");
                }
            }
        }
        let waited = self.child.wait();
        if !thread::panicking() {
            waited.expect("reap child fixture");
        }
    }
}

#[test]
fn process_fixture() {
    let Some(root) = std::env::var_os("CRON_PERSON_WINDOWS_PROCESS_FIXTURE") else {
        return;
    };
    std::fs::write(Path::new(&root).join("ready"), b"ready").expect("child readiness");
    loop {
        thread::park();
    }
}

#[test]
fn dropping_unwaited_process_terminates_and_reaps_owned_child() {
    let mut fixture = Fixture::new();
    drop(Process::new(
        fixture
            .child
            .as_handle()
            .try_clone_to_owned()
            .expect("owned process handle"),
    ));
    let status = fixture
        .child
        .try_wait()
        .expect("child state")
        .expect("child terminated before drop returns");
    assert!(!status.success());
}

#[test]
fn disarmed_reader_guard_leaves_the_owned_process_running() {
    let mut fixture = Fixture::new();
    thread::scope(|scope| {
        let mut reader = Process::new(fixture.child.as_handle());
        scope.spawn(move || reader.disarm()).join().expect("reader");
    });
    assert!(fixture.child.try_wait().expect("child state").is_none());
}

#[test]
fn output_read_failure_terminates_and_reaps_live_child() {
    for stream in [1, 2] {
        let mut fixture = Fixture::new();
        let unreadable =
            File::create(fixture.root.path().join("write-only")).expect("write-only fixture");
        let mut pipes = [None, None, None];
        pipes[stream] = Some(unreadable);
        let error =
            output(fixture.child.as_handle(), pipes, None).expect_err("actual read-access failure");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(
            fixture.child.try_wait().expect("child state").is_some(),
            "failed reader left child alive"
        );
    }
}
