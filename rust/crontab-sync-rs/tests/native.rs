#![cfg(unix)]
use crontab_rs::native::{BLOCK_END, BLOCK_START, SystemCrontab};
use crontab_sync_rs::sync::{self, Error, Invocation};
use filelock_rs::filelock::{self, LockFile};
use std::{
    error::Error as _,
    ffi::OsString,
    fs, io,
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use store_rs::store::{Directory, Record, Store};
use tempfile::TempDir;

struct Fixture {
    root: TempDir,
    store: Store,
    system: SystemCrontab,
    table: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("fixture directory");
        let bin = root.path().join("bin");
        fs::create_dir(&bin).expect("fixture bin");
        let executable = bin.join("crontab");
        fs::write(
            &executable,
            include_bytes!("../../reference/crontab-sync/crontab.sh"),
        )
        .expect("fixture program");
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))
            .expect("fixture executable");
        let table = root.path().join("table");
        let store = Store::new(root.path().join("state/allowed.json")).expect("fixture store");
        let mut system = SystemCrontab::inherited().expect("process options");
        for (key, value) in [
            ("PATH", bin.into_os_string()),
            ("TEST_CRONTAB_FILE", table.clone().into_os_string()),
            ("TEST_CRONTAB_READ_ERROR", OsString::new()),
            ("TEST_CRONTAB_WRITE_ERROR", OsString::new()),
            ("TEST_CRONTAB_READ_BARRIER", OsString::new()),
        ] {
            system.environment.insert(key.into(), value);
        }
        Self {
            root,
            store,
            system,
            table,
        }
    }
    fn allow(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let dir = self.root.path().join(name);
        fs::create_dir(&dir).expect("project");
        fs::write(dir.join(".cronrc"), bytes).expect("cronrc");
        self.store.allow(&dir).expect("approval");
        dir
    }
    fn sync(&self) -> sync::Result<sync::Synced> {
        sync::sync(
            &self.store,
            Path::new("/opt/cron-person"),
            Path::new("/config"),
            &self.system,
        )
    }
    fn uninstall(&self) -> sync::Result<()> {
        sync::uninstall(
            self.store.path().parent().expect("state parent"),
            &self.system,
        )
    }
}

#[test]
fn generation_is_snapshot_only_and_byte_preserving() {
    let fixture = Fixture::new();
    let dir = fixture.allow("app", b"SECRET=keep-in-runner\n@daily echo '%' '\\\\'\n");
    let (directories, skipped) = fixture.store.schedulable().expect("snapshot");
    assert!(skipped.is_empty());
    fs::remove_file(dir.join(".cronrc")).expect("remove after snapshot");
    let invocation = Invocation {
        bin: Path::new("/bin/tool"),
        store: fixture.store.path(),
        config: Path::new("/config"),
    };
    let block = sync::generate_block(&directories, invocation).expect("snapshot generation");
    assert!(block.windows(4).any(|part| part == b"echo"));
    assert!(!block.windows(6).any(|part| part == b"SECRET"));
    assert!(block.starts_with(BLOCK_START));
    assert!(block.ends_with(BLOCK_END));
    assert_ne!(block.last(), Some(&b'\n'));
    let mut raw = directories;
    raw[0].record.dir = OsString::from_vec(b"/raw-\xff".to_vec()).into();
    raw[0].file.tasks[0].command = b"raw\xfe".to_vec();
    let block = sync::generate_block(&raw, invocation).expect("raw bytes");
    assert!(block.contains(&0xff));
    assert!(block.contains(&0xfe));
    raw[0].record.path = OsString::from_vec(b"/path-\xfd".to_vec()).into();
    raw[0].file.tasks[0].command.push(0);
    let error = sync::generate_block(&raw, invocation).expect_err("NUL rejected");
    assert_eq!(
        error.error_bytes(),
        b"task in /path-\xfd must not contain line breaks or NUL"
    );
    assert!(error.source().is_none());
    assert!(format!("{error}").contains("task in"));
    assert_eq!(error.raw_os_error(), None);
}

#[test]
fn cron_arguments_survive_the_outer_shell() {
    for input in [
        b"".as_slice(),
        b"plain",
        b"spaces 'quotes' $() ` ; &",
        b"%",
        b"\\%",
        b"\\\\%",
        b"\\\\\\%",
        b"trailing\\",
        b"raw\xff",
    ] {
        let quoted = sync::quote_cron_arg(input);
        // Every percent emitted by the generator has one cron escape. Quote
        // boundaries isolate adjacent backslashes before cron examines them.
        let mut processed = Vec::new();
        let mut at = 0;
        while at < quoted.len() {
            if quoted[at] == b'\\' && quoted.get(at + 1) == Some(&b'%') {
                processed.push(b'%');
                at += 2;
            } else {
                processed.push(quoted[at]);
                at += 1;
            }
        }
        let command = [b"printf '%s' ".as_slice(), processed.as_slice()].concat();
        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(OsString::from_vec(command))
            .output()
            .expect("outer shell");
        assert!(output.status.success(), "{:?}", output.stderr);
        assert_eq!(output.stdout, input);
    }
}

#[test]
fn snapshots_skip_changed_missing_orphan_and_nonregular_files() {
    let fixture = Fixture::new();
    fixture.allow("active", b"@daily active\n");
    let changed = fixture.allow("changed", b"@daily approved\n");
    fs::write(changed.join(".cronrc"), b"@hourly changed\n").expect("change");
    let missing = fixture.allow("missing", b"@daily missing\n");
    fs::remove_file(missing.join(".cronrc")).expect("remove file");
    let orphan = fixture.allow("orphan", b"@daily orphan\n");
    fs::remove_dir_all(orphan).expect("remove directory");
    let special = fixture.allow("special", b"@daily special\n");
    fs::remove_file(special.join(".cronrc")).expect("replace file");
    fs::create_dir(special.join(".cronrc")).expect("directory cronrc");
    fixture.allow("empty", b"ENV=value\n");
    let result =
        sync::preview(&fixture.store, Path::new("/tool"), Path::new("/config")).expect("preview");
    assert_eq!(result.scheduled, 2);
    assert_eq!(result.skipped.len(), 4);
    assert!(result.block.windows(6).any(|part| part == b"active"));
    let result = fixture.sync().expect("sync");
    assert_eq!(result.scheduled, 2);
    assert_eq!(result.skipped.len(), 4);
    let first = fs::read(&fixture.table).expect("installed");
    fixture.sync().expect("idempotent sync");
    assert_eq!(fs::read(&fixture.table).expect("reread"), first);
    fs::write(fixture.store.path(), b"{").expect("damage authorization");
    let error = sync::preview(&fixture.store, Path::new("/tool"), Path::new("/config"))
        .expect_err("corrupt store");
    assert!(error.source().is_some());
    assert!(format!("{error}").contains("loading store"));
    fixture
        .uninstall()
        .expect("uninstall ignores authorization");
    assert_eq!(fs::read(&fixture.table).expect("cleaned table"), b"");
    let lock = LockFile::open(
        fixture
            .store
            .path()
            .parent()
            .expect("parent")
            .join("crontab.lock"),
    )
    .expect("probe lock");
    filelock::try_lock(&lock).expect("lock was released");
    filelock::unlock(&lock).expect("probe unlock");
}

#[test]
fn updates_preserve_user_bytes_and_never_overwrite_after_failure() {
    let mut fixture = Fixture::new();
    fixture.allow("app", b"@daily true\n");
    for table in [
        [
            b"user\xff\n".as_slice(),
            BLOCK_START,
            b"\nold\n",
            BLOCK_END,
            b"\nlast\r\n",
        ]
        .concat(),
        b"@daily user\n".to_vec(),
    ] {
        fs::write(&fixture.table, &table).expect("initial table");
        fixture.sync().expect("sync");
        fixture.uninstall().expect("uninstall");
        let cleaned = fs::read(&fixture.table).expect("user content");
        assert!(cleaned.starts_with(table.split(|byte| *byte == b'\n').next().expect("line")));
        assert!(
            !cleaned
                .windows(BLOCK_START.len())
                .any(|part| part == BLOCK_START)
        );
    }
    for table in [
        [BLOCK_START, b"\nunclosed"].concat(),
        [BLOCK_END, b"\n"].concat(),
        [
            BLOCK_START,
            b"\n",
            BLOCK_END,
            b"\n",
            BLOCK_START,
            b"\n",
            BLOCK_END,
        ]
        .concat(),
    ] {
        fs::write(&fixture.table, &table).expect("malformed table");
        assert!(fixture.sync().is_err());
        assert!(fixture.uninstall().is_err());
        assert_eq!(fs::read(&fixture.table).expect("unchanged"), table);
    }
    fs::write(&fixture.table, b"user\n").expect("safe table");
    for key in ["TEST_CRONTAB_READ_ERROR", "TEST_CRONTAB_WRITE_ERROR"] {
        fixture
            .system
            .environment
            .insert(key.into(), "denied".into());
        let error = fixture.sync().expect_err("process failure");
        assert!(format!("{error}").contains("denied"));
        assert_eq!(error.raw_os_error(), None);
        assert!(fixture.uninstall().is_err());
        assert_eq!(fs::read(&fixture.table).expect("no overwrite"), b"user\n");
        fixture
            .system
            .environment
            .insert(key.into(), OsString::new());
    }
    fixture.system.environment.insert(
        "PATH".into(),
        fixture.root.path().join("no-bin").into_os_string(),
    );
    let error = fixture.sync().expect_err("missing executable");
    assert!(format!("{error}").contains("not found"));
}

#[test]
fn validation_precedes_installation_and_lock_errors_keep_sources() {
    let fixture = Fixture::new();
    fixture.allow("app", b"@daily true\n");
    let error = sync::sync(
        &fixture.store,
        Path::new("/tool"),
        Path::new("bad\nconfig"),
        &fixture.system,
    )
    .expect_err("unsafe path");
    assert!(format!("{error}").starts_with("generating managed crontab block:"));
    assert!(error.source().is_some());
    assert!(!fixture.table.exists());
    let state = fixture.store.path().parent().expect("state");
    fs::remove_file(state.join("crontab.lock")).expect("remove released lock");
    fs::create_dir(state.join("crontab.lock")).expect("lock blocker");
    let error = fixture.sync().expect_err("lock failure");
    assert!(format!("{error}").contains("locking crontab updates"));
    assert!(error.raw_os_error().is_some());
    assert!(error.source().is_some());
    assert!(fixture.uninstall().is_err());
    fs::remove_dir_all(state).expect("remove blockers");
    fs::write(state, b"blocked").expect("state file");
    let error = fixture.uninstall().expect_err("mkdir failure");
    assert!(format!("{error}").contains("mkdir"));
    assert!(error.source().is_some());
    assert_eq!(error.raw_os_error(), Some(20));
    let typed = Error::Io(filelock::Error::Os(io::Error::from_raw_os_error(5)));
    assert!(typed.source().is_some());
    assert_eq!(typed.raw_os_error(), Some(5));
    assert!(!typed.error_bytes().is_empty());
}

#[test]
fn rejected_directory_and_task_controls_do_not_leave_partial_blocks() {
    let empty = Directory {
        record: Record {
            dir: PathBuf::from(""),
            ..Record::default()
        },
        file: cronrc_rs::port::native::CronFile {
            path: PathBuf::new(),
            dir: PathBuf::new(),
            hash: String::new(),
            env: Default::default(),
            tasks: Vec::new(),
        },
    };
    let invocation = Invocation {
        bin: Path::new("tool"),
        store: Path::new("/store"),
        config: Path::new("/config"),
    };
    assert!(sync::generate_block(&[empty], invocation).is_err());
    assert!(
        sync::generate_block(
            &[],
            Invocation {
                store: Path::new(" \t\u{85}\u{a0}"),
                ..invocation
            }
        )
        .is_err()
    );
    assert!(
        sync::generate_block(
            &[],
            Invocation {
                bin: Path::new("bad\0bin"),
                ..invocation
            }
        )
        .is_err()
    );
    assert!(
        sync::generate_block(
            &[],
            Invocation {
                bin: Path::new(""),
                ..invocation
            }
        )
        .is_ok()
    );
}

#[test]
fn directory_creation_reports_the_failing_ancestor_and_raw_nul() {
    let fixture = Fixture::new();
    let blocked = fixture.root.path().join("blocked");
    fs::write(&blocked, b"file").expect("ancestor blocker");
    let error =
        sync::uninstall(&blocked.join("child"), &fixture.system).expect_err("ancestor file");
    assert_eq!(error.raw_os_error(), Some(20));
    assert_eq!(
        error.error_bytes(),
        [
            b"locking crontab updates: mkdir ".as_slice(),
            blocked.as_os_str().as_encoded_bytes(),
            b": not a directory"
        ]
        .concat()
    );
    let nul = fixture
        .root
        .path()
        .join(OsString::from_vec(b"nul\0raw".to_vec()));
    let error = sync::uninstall(&nul, &fixture.system).expect_err("NUL path");
    assert_eq!(error.raw_os_error(), Some(22));
    assert!(error.error_bytes().ends_with(b"nul\0raw: invalid argument"));
    assert!(!fixture.table.exists());
}
