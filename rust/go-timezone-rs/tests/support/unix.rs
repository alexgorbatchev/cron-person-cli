use super::*;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "go-tz-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove owned timezone fixture");
    }
}

fn tzif(offset: i32) -> Vec<u8> {
    let mut bytes = b"TZif".to_vec();
    bytes.resize(20, 0);
    for count in [0_u32, 0, 0, 0, 1, 4] {
        bytes.extend_from_slice(&count.to_be_bytes());
    }
    bytes.extend_from_slice(&offset.to_be_bytes());
    bytes.extend_from_slice(b"\0\0RAW\0");
    bytes
}

// A stored entry with explicit headers exercises Go's ZIP contract, without
// relying on a system timezone database or a ZIP library's repair behavior.
fn stored_zip(name: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut local = vec![0; 30];
    local[..4].copy_from_slice(&0x04034b50_u32.to_le_bytes());
    local[18..22].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    local[22..26].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
    local.extend_from_slice(name);
    local.extend_from_slice(bytes);
    let central_offset = local.len() as u32;
    let mut central = vec![0; 46];
    central[..4].copy_from_slice(&0x02014b50_u32.to_le_bytes());
    central[20..24].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    central[24..28].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
    central.extend_from_slice(name);
    let mut tail = vec![0; 22];
    tail[..4].copy_from_slice(&0x06054b50_u32.to_le_bytes());
    tail[8..10].copy_from_slice(&1_u16.to_le_bytes());
    tail[10..12].copy_from_slice(&1_u16.to_le_bytes());
    tail[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());
    tail[16..20].copy_from_slice(&central_offset.to_le_bytes());
    [local, central, tail].concat()
}

#[test]
fn exact_stored_zip_entry_and_local_header_must_agree() {
    let fixture = Fixture::new();
    let original = stored_zip(b"Test/Raw", &tzif(20730));
    let path = fixture.write("zoneinfo.zip", &original);
    let location = source(&path, b"Test/Raw").unwrap();
    assert_eq!(location.lookup(0).offset_seconds(), 20730);
    assert_eq!(location.lookup(0).abbreviation(), b"RAW");
    assert!(source(&path, b"Test/Missing").is_none());
    let central = 30 + b"Test/Raw".len() + tzif(20730).len();
    for (offset, value) in [
        (0, 0),
        (8, 8),
        (26, 0),
        (30, b'X'),
        (central, 0),
        (central + 10, 8),
        (central + 24, 255),
        (original.len() - 22, 0),
    ] {
        let mut malformed = original.clone();
        malformed[offset] = value;
        std::fs::write(&path, malformed).unwrap();
        assert!(source(&path, b"Test/Raw").is_none(), "offset {offset}");
    }
    std::fs::write(&path, b"short").unwrap();
    assert!(source(&path, b"Test/Raw").is_none());
}

#[test]
fn owned_sources_preserve_search_order_absolute_paths_and_goroot_fallback() {
    let fixture = Fixture::new();
    let direct = fixture.write("raw", &tzif(-1234));
    for prefix in ["", ":"] {
        let value = OsString::from(format!("{prefix}{}", direct.display()));
        assert_eq!(
            load_with(Some(&value), None)
                .unwrap()
                .lookup(0)
                .offset_seconds(),
            -1234
        );
    }
    assert_eq!(
        load_from(b"raw", &[&fixture.0], None)
            .unwrap()
            .lookup(0)
            .offset_seconds(),
        -1234
    );
    let root = fixture.0.join("toolchain");
    std::fs::create_dir_all(root.join("lib/time")).unwrap();
    std::fs::write(
        root.join("lib/time/zoneinfo.zip"),
        stored_zip(b"Fallback/Only", &tzif(90)),
    )
    .unwrap();
    assert_eq!(
        load_from(b"Fallback/Only", &[&fixture.0], Some(root.into_os_string()))
            .unwrap()
            .lookup(0)
            .offset_seconds(),
        90
    );
    for value in ["", "UTC", ":UTC", ":"] {
        assert!(load_with(Some(OsStr::new(value)), None).is_none());
    }
    assert!(load_from(b"absent", &[&fixture.0], Some(OsString::new())).is_none());
    assert!(load_with(Some(fixture.0.join("absent-zone").as_os_str()), None).is_none());
}

#[test]
fn read_bounds_reject_truncation_overflow_and_oversized_files() {
    let fixture = Fixture::new();
    let path = fixture.write("bytes", b"01234567");
    let mut file = File::open(&path).unwrap();
    assert_eq!(read_at(&mut file, 2, 3).unwrap(), b"234");
    assert_eq!(read_at(&mut file, 8, 0).unwrap(), b"");
    assert!(read_at(&mut file, 8, 1).is_none());
    assert!(read_at(&mut file, u64::MAX, 1).is_none());
    assert_eq!(little(b"\x01\x02", 0, 2), Some(513));
    assert!(little(b"", usize::MAX, 2).is_none());
    let mut file = File::create(&path).unwrap();
    file.set_len(MAX_FILE as u64 + 1).unwrap();
    file.flush().unwrap();
    drop(file);
    assert!(read_file(&path).is_none());
    assert!(read_file(&fixture.0).is_none());
}
