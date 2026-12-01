//! Exercise real filesystem and object-reader failures without external services.
use base64::Engine;
use cron_person_verify_release::{archive, buildinfo, compat, native, verifier};
use serde_json::Value;
use std::fs::File;
use std::io::Cursor;

fn fixtures() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures.json")).unwrap()
}
fn bytes(case: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(case["input"]["data"].as_str().unwrap())
        .unwrap()
}

#[test]
fn checksum_and_copy_failures_keep_the_actual_path_and_operation() {
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("missing");
    let error = File::open(&missing).unwrap_err();
    let expected = compat::path_error("open", &missing, &error);
    assert_eq!(archive::sha256(&missing).unwrap_err(), expected);
    assert_eq!(archive::checksums(&missing).unwrap_err(), expected);
    assert_eq!(
        native::check_binary(&missing, "1.2.3", "linux", "amd64").unwrap_err(),
        expected.context(b"reading build info: could not read Go build info: ")
    );
    assert_eq!(
        archive::write_executable(&missing.join("child"), &mut Cursor::new(b"x")).unwrap_err(),
        compat::path_error(
            "open",
            &missing.join("child"),
            &File::create(missing.join("child")).unwrap_err()
        )
    );
    let empty = fixture.path().join("empty");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(
        archive::sha256(&empty).unwrap(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let mut readonly = File::open(&empty).unwrap();
    assert_eq!(
        archive::copy_to(&mut Cursor::new(b""), &mut readonly, &empty).unwrap(),
        0
    );
    let error = archive::copy_to(&mut Cursor::new(b"data"), &mut readonly, &empty).unwrap_err();
    assert!(
        error.as_bytes().starts_with(
            compat::path_error("write", &empty, &std::io::Error::other("")).as_bytes()
        )
    );
    assert_eq!(std::fs::read(&empty).unwrap(), b"");
    #[cfg(unix)]
    {
        let error = archive::sha256(fixture.path()).unwrap_err();
        assert!(error.as_bytes().starts_with(b"read "));
        assert!(archive::checksums(fixture.path()).is_err());
    }
}

#[test]
fn archive_open_and_parent_failures_happen_before_payload_decoding() {
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("missing.zip");
    let target = fixture.path().join("created/binary");
    let error = archive::extract(&missing, "binary", &target).unwrap_err();
    assert_eq!(
        error,
        compat::path_error("open", &missing, &File::open(&missing).unwrap_err())
    );
    assert!(target.parent().unwrap().is_dir());
    let blocked = fixture.path().join("blocked");
    std::fs::write(&blocked, b"file").unwrap();
    assert!(
        archive::extract(&missing, "binary", &blocked.join("binary"))
            .unwrap_err()
            .as_bytes()
            .starts_with(b"mkdir ")
    );
    for (name, payload, expected) in [
        ("empty.tar.gz", b"".as_slice(), "EOF"),
        ("invalid.zip", b"not a zip", "zip: not a valid zip file"),
        (
            "invalid.tar.gz",
            b"not a gzip stream",
            "gzip: invalid header",
        ),
    ] {
        let source = fixture.path().join(name);
        std::fs::write(&source, payload).unwrap();
        assert_eq!(
            archive::extract(&source, "binary", &target)
                .unwrap_err()
                .as_bytes(),
            expected.as_bytes()
        );
    }
    // Selecting a valid member must still report the destination open error.
    for case in fixtures().into_iter().filter(|case| {
        case["id"].as_str().unwrap().starts_with("archive-")
            && case["id"].as_str().unwrap().ends_with("-selected")
    }) {
        let source = fixture.path().join(case["input"]["name"].as_str().unwrap());
        std::fs::write(&source, bytes(&case)).unwrap();
        assert!(
            archive::extract(&source, "cron-person", fixture.path())
                .unwrap_err()
                .as_bytes()
                .starts_with(b"open ")
        );
    }
}

#[test]
fn slice_buildinfo_reader_matches_file_reader_for_every_retained_object() {
    for case in fixtures()
        .into_iter()
        .filter(|case| case["id"].as_str().unwrap().starts_with("legacy-"))
    {
        let data = bytes(&case);
        assert_eq!(
            buildinfo::settings(&data),
            buildinfo::settings_reader(&mut Cursor::new(&data)),
            "{}",
            case["id"]
        );
    }
    let error = native::identity(b"", b"\xff", "x86_64-unknown-linux-gnu").unwrap_err();
    assert_eq!(
        error.as_bytes(),
        b"native version must be an ASCII semantic version of at most 128 bytes"
    );
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("missing");
    assert!(
        verifier::check_running_version(&missing, "1.2.3")
            .unwrap_err()
            .as_bytes()
            .starts_with(b"running --version: fork/exec ")
    );
}

#[test]
fn byte_diagnostics_and_config_strings_preserve_their_boundary_contracts() {
    let diagnostic = compat::Diagnostic::from(b"before\xffafter".to_vec());
    for (needle, expected) in [
        ("", true),
        ("before", true),
        ("after", true),
        ("absent", false),
    ] {
        assert_eq!(diagnostic.contains(needle), expected);
    }
    let value: cron_person_verify_release::config_string::ConfigString =
        serde_json::from_str("\"binary\"").unwrap();
    assert_eq!(value, *"binary");
    assert!(
        serde_json::from_str::<cron_person_verify_release::config_string::ConfigString>("42")
            .is_err()
    );
    let raw =
        cron_person_verify_release::config_string::ConfigString::from(b"raw\xff\xfe\xe2".to_vec());
    assert_eq!(
        serde_json::to_string(&raw).unwrap(),
        "\"raw\u{fffd}\u{fffd}\u{fffd}\""
    );
}
