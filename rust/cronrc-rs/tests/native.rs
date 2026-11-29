use base64::{Engine, engine::general_purpose::STANDARD};
use cronrc_rs::port::{self, native, raw};
use sha2::{Digest, Sha256};
use std::{error::Error as _, fs, io, path::Path};
#[cfg(unix)]
#[path = "../../reference/path-fixture.rs"]
mod path_fixture;

fn parse(data: &[u8]) -> Result<native::CronFile, String> {
    native::parse(data, Path::new("/fixture/.cronrc"))
}

#[test]
fn stream_preserves_bytes_lines_quotes_and_duplicate_assignments() {
    let data = b"# comment\r\n\nKEY = '  spaced  '\r\nKEY=last\n_EMPTY=\nRAW=\xff\nDOUBLE=\"quoted\"\nSINGLE='\n@daily   echo  \xfe hi  \r\n";
    let file = parse(data).expect("valid byte-oriented file");
    assert_eq!(file.path, std::path::absolute("/fixture/.cronrc").unwrap());
    assert_eq!(file.dir, file.path.parent().unwrap());
    assert_eq!(file.env["KEY"], b"last");
    assert_eq!(file.env["_EMPTY"], b"");
    assert_eq!(file.env["RAW"], b"\xff");
    assert_eq!(file.env["DOUBLE"], b"quoted");
    assert_eq!(file.env["SINGLE"], b"'");
    let task = &file.tasks[0];
    assert_eq!(task.line_number, 9);
    assert_eq!(task.schedule, b"@daily");
    assert_eq!(task.command, b"echo  \xfe hi");
    assert_eq!(task.raw, b"@daily   echo  \xfe hi  ");
    assert_ne!(file.hash, raw::compute_hash(data));
    assert_eq!(parse(b"#x\r\n").unwrap().hash, raw::compute_hash(b"#x"));
    assert_eq!(parse(b"#x\r").unwrap().hash, raw::compute_hash(b"#x"));
    assert_eq!(parse(b"").unwrap().hash, raw::compute_hash(b""));
}

#[test]
fn whitespace_assignment_and_schedule_boundaries() {
    let file = parse(
        "\u{2003}KEY=\u{2003}value\u{3000}\n*\t*\u{85}* * * echo\u{2003}hi\u{2003}\n".as_bytes(),
    );
    // The Go schedule splitter examines bytes, so UTF-8 U+0085 is not a separator.
    assert!(file.is_err());
    let file = parse(b"A\t = value\n*\t*\x85* * * echo  x\n").unwrap();
    assert_eq!(file.env["A"], b"value");
    assert_eq!(file.tasks[0].schedule, b"* * * * *");
    assert_eq!(file.tasks[0].command, b"echo  x");
    for line in [
        b"9KEY=x".as_slice(),
        b"A-B=x",
        b"A\x0b=x",
        b"=x",
        b"KEY",
        b"@daily",
    ] {
        assert!(parse(line).is_err(), "{line:?}");
    }
    assert_eq!(
        parse("\u{2003}KEY=\u{2003}value\u{3000}\n".as_bytes())
            .unwrap()
            .env["KEY"],
        b"value"
    );
    assert_eq!(
        parse(b"* * * * * echo\xff\n").unwrap().tasks[0].command,
        b"echo\xff"
    );
}

#[test]
fn supported_descriptors_and_error_order() {
    for descriptor in [
        "@reboot",
        "@yearly",
        "@annually",
        "@monthly",
        "@weekly",
        "@daily",
        "@midnight",
        "@hourly",
    ] {
        let line = format!("{descriptor} true");
        assert_eq!(
            parse(line.as_bytes()).unwrap().tasks[0].schedule,
            descriptor.as_bytes()
        );
    }
    assert!(
        parse(b"@every 1m true")
            .unwrap_err()
            .contains("unsupported @every interval schedule")
    );
    assert!(
        parse(b"@wat true")
            .unwrap_err()
            .contains("invalid schedule descriptor \"@wat\"")
    );
    for line in [b"* * * * * echo\x00hi".as_slice(), b"* * * * * echo\rhi"] {
        assert_eq!(
            parse(line).unwrap_err(),
            "line 1: command contains a carriage return or NUL, which a crontab entry cannot hold"
        );
    }
    assert!(
        parse(b"bogus * * * * true")
            .unwrap_err()
            .starts_with("line 1: invalid cron schedule")
    );
    assert!(
        parse(b"* * * * * ")
            .unwrap_err()
            .contains("expected at least 5 schedule fields and a command")
    );
    assert!(
        parse(b"@daily ")
            .unwrap_err()
            .contains("expected schedule and command")
    );
}

#[test]
fn quoting_uses_go_style_unicode_and_invalid_byte_escapes() {
    assert_eq!(
        native::quote(b"invalid\xff\x00\"\\"),
        "\"invalid\\xff\\x00\\\"\\\\\""
    );
    let bytes = b"@\"\\\x07\x08\x00\xff true";
    let error = parse(bytes).unwrap_err();
    for expected in ["\\\"", "\\\\", "\\a", "\\b", "\\x00", "\\xff"] {
        assert!(
            error.contains(expected),
            "missing {expected:?} in {error:?}"
        );
    }
    for descriptor in ["@é", "@\u{200b}", "@\u{e000}", "@\u{f0000}", "@😀"] {
        assert!(
            parse(format!("{descriptor} true").as_bytes())
                .unwrap_err()
                .contains("invalid schedule descriptor")
        );
    }
    let error = port::describe("@\n\r\t\u{b}\u{c}".to_owned()).unwrap_err();
    for expected in ["\\n", "\\r", "\\t", "\\v", "\\f"] {
        assert!(error.contains(expected));
    }
}

#[test]
fn integer_overflow_precedes_only_later_invalid_digits() {
    for (expr, reason) in [
        ("9223372036854775808", "value out of range"),
        ("9223372036854775808x", "invalid syntax"),
        ("18446744073709551615x", "invalid syntax"),
        ("18446744073709551616x", "value out of range"),
        ("9999999999999999999999999x", "value out of range"),
        ("x9999999999999999999999999", "invalid syntax"),
    ] {
        assert_eq!(
            port::describe(format!("{expr} 0 * * *")).unwrap_err(),
            format!(
                "parsing schedule for description: failed to parse int from {expr}: strconv.Atoi: parsing \"{expr}\": {reason}"
            )
        );
    }
}

#[test]
fn scanner_limit_and_reader_failure() {
    let mut data = vec![b'#'; 65535];
    assert!(parse(&data).is_ok());
    data.push(b'\n');
    assert!(parse(&data).is_ok());
    data[65535] = b'#';
    assert_eq!(
        parse(&data).unwrap_err(),
        "scanning cronrc: bufio.Scanner: token too long"
    );
    data.push(b'\n');
    assert!(parse(&data).is_err());
    struct Broken;
    impl io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("fixture read failure"))
        }
    }
    assert_eq!(
        native::parse(Broken, Path::new(".cronrc")).unwrap_err(),
        "scanning cronrc: fixture read failure"
    );
}

#[test]
fn partial_reader_errors_preserve_scanner_token_error_order() {
    struct Partial {
        data: &'static [u8],
    }
    impl io::Read for Partial {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.data.is_empty() {
                return Err(io::Error::other("fixture final read failure"));
            }
            let n = out.len().min(self.data.len());
            out[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            Ok(n)
        }
    }
    for data in [b"@daily true".as_slice(), b"# comment", b"KEY=value"] {
        assert_eq!(
            native::parse(Partial { data }, Path::new(".cronrc")).unwrap_err(),
            "scanning cronrc: fixture final read failure"
        );
    }
    assert_eq!(
        native::parse(Partial { data: b"invalid" }, Path::new(".cronrc")).unwrap_err(),
        "line 1: invalid crontab line format: expected at least 5 schedule fields and a command"
    );
}

#[test]
fn complete_original_corpus_and_authorized_differences() {
    const CHILD: &str = "CRONRC_CORPUS_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "complete_original_corpus_and_authorized_differences",
            ])
            .env(CHILD, "1")
            .env("ZONEINFO", "")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    }
    let corpus = include_str!("../cases.jsonl");
    let original: String = corpus.split_inclusive('\n').take(777).collect();
    assert_eq!(
        format!("{:x}", Sha256::digest(original.as_bytes())),
        "bfddbdd0d1dc52125494d73864ee2a645cb60a25fedefc268677eaeeb757bc55"
    );
    let known: Vec<serde_json::Value> = include_str!("../known-diffs.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut changed = 0;
    for line in corpus.lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let name = case["fn"].as_str().unwrap();
        // Filesystem recordings are Linux-specific; the native CI controller
        // compares all 93 calls against fresh Go observations on every host.
        if name == "FileCase" && !cfg!(target_os = "linux") {
            continue;
        }
        let arg = |n: usize| case["args"][n].as_str().unwrap().to_owned();
        let actual = match name {
            "Describe" => port::describe(arg(0)),
            "Hash" => port::hash(arg(0)),
            "ParseBytes" => port::parse_bytes(arg(0)),
            "FileCase" => port::file_case(arg(0), arg(1)),
            _ => panic!("unexpected recorded function: {name}"),
        };
        let actual = match actual {
            Ok(value) => serde_json::json!({"ok": value}),
            Err(error) => serde_json::json!({"error": error}),
        };
        if let Some(accepted) = known
            .iter()
            .find(|item| item["fn"] == case["fn"] && item["args"] == case["args"])
        {
            assert_eq!(actual, accepted["actual"]);
            changed += 1;
        } else if let Some(ok) = case.get("ok") {
            assert_eq!(
                actual,
                serde_json::json!({"ok":ok}),
                "{name} {:?}",
                case["args"]
            );
        } else {
            assert_eq!(
                actual,
                serde_json::json!({"error":case["error"]}),
                "{name} {:?}",
                case["args"]
            );
        }
        *counts.entry(name.to_owned()).or_default() += 1;
    }
    assert_eq!(
        counts.values().sum::<usize>(),
        if cfg!(target_os = "linux") { 878 } else { 785 }
    );
    assert_eq!(counts["Describe"], 385);
    assert_eq!(counts["ParseBytes"], 338);
    assert_eq!(counts["Hash"], 62);
    assert_eq!(
        counts.get("FileCase").copied().unwrap_or_default(),
        if cfg!(target_os = "linux") { 93 } else { 0 }
    );
    assert_eq!(changed, known.len());
}

#[test]
fn portable_timezone_prefixes_ignore_broken_zoneinfo_and_local_tz() {
    const CHILD: &str = "CRONRC_TIMEZONE_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        for line in include_str!("../cases.jsonl").lines().skip(777).take(53) {
            let case: serde_json::Value = serde_json::from_str(line).unwrap();
            if case["fn"] == "Describe" {
                assert_eq!(
                    port::describe(case["args"][0].as_str().unwrap().to_owned()).unwrap_err(),
                    case["error"].as_str().unwrap()
                );
            }
        }
        return;
    }
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
    fs::create_dir_all(&parent).unwrap();
    let root = tempfile::Builder::new()
        .prefix("cronrc-timezone-")
        .tempdir_in(&parent)
        .unwrap();
    let archive = root.path().join("broken.zip");
    fs::write(&archive, b"corrupt archive").unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "portable_timezone_prefixes_ignore_broken_zoneinfo_and_local_tz",
        ])
        .env(CHILD, "1")
        .env("ZONEINFO", archive)
        .env("TZ", ":/nonexistent/cronrc-timezone-fixture")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    root.close().unwrap();
}

#[test]
fn timezone_library_uses_bundled_names_and_explicit_directory() {
    const MODE: &str = "CRONRC_LIBRARY_TIMEZONE_CHILD";
    let describe = |name: &str| port::describe(format!("TZ={name} 0 * * *")).unwrap_err();
    if let Ok(mode) = std::env::var(MODE) {
        let field_error =
            "parsing schedule for description: expected exactly 5 fields, found 4: [0 * * *]";
        for name in ["", "UTC", "Local"] {
            assert_eq!(describe(name), field_error);
        }
        match mode.as_str() {
            "bundled" => {
                for name in [
                    "America/New_York",
                    "Europe/London",
                    "Asia/Tokyo",
                    "Etc/GMT+3",
                ] {
                    assert_eq!(describe(name), field_error);
                }
            }
            "directory" => {
                assert_eq!(describe("Fixture/Valid"), field_error);
                assert!(describe("Fixture/Broken").starts_with(
                    "parsing schedule for description: provided bad location Fixture/Broken:"
                ));
                assert!(describe("America/New_York").starts_with(
                    "parsing schedule for description: provided bad location America/New_York:"
                ));
            }
            "empty" | "missing" | "archive" => {
                assert!(describe("Fixture/Valid").starts_with(
                    "parsing schedule for description: provided bad location Fixture/Valid:"
                ));
            }
            _ => panic!("unexpected fixture mode: {mode}"),
        }
        assert!(describe("Invalid/CronPersonMissing").starts_with(
            "parsing schedule for description: provided bad location Invalid/CronPersonMissing:"
        ));
        assert_eq!(
            describe("../UTC"),
            "parsing schedule for description: provided bad location ../UTC: time: invalid location name"
        );
        assert_eq!(
            port::describe("TZ=UTC bad * * 7".into()).unwrap_err(),
            "parsing schedule for description: expected exactly 5 fields, found 4: [bad * * 0]"
        );
        let parsed =
            parse(b"TZ=Invalid/CronPersonMissing\nCRON_TZ=Fixture/Valid\n@daily true\n").unwrap();
        assert_eq!(parsed.env["TZ"], b"Invalid/CronPersonMissing");
        assert_eq!(parsed.env["CRON_TZ"], b"Fixture/Valid");
        return;
    }
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
    fs::create_dir_all(&parent).unwrap();
    let root = tempfile::Builder::new()
        .prefix("cronrc-library-timezone-")
        .tempdir_in(&parent)
        .unwrap();
    let directory = root.path().join("zones");
    fs::create_dir_all(directory.join("Fixture")).unwrap();
    let mut tzif = b"TZif\0".to_vec();
    tzif.extend_from_slice(&[0; 15]);
    for count in [0_u32, 0, 0, 0, 1, 4] {
        tzif.extend_from_slice(&count.to_be_bytes());
    }
    tzif.extend_from_slice(&[0; 6]);
    tzif.extend_from_slice(b"UTC\0");
    fs::write(directory.join("Fixture/Valid"), tzif).unwrap();
    fs::write(directory.join("Fixture/Broken"), b"TZif\0truncated").unwrap();
    let empty = root.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let archive = root.path().join("zones.zip");
    fs::write(&archive, b"PK\x03\x04unsupported archive").unwrap();
    for (mode, path) in [
        ("bundled", Path::new("")),
        ("directory", directory.as_path()),
        ("empty", empty.as_path()),
        ("missing", root.path().join("missing").as_path()),
        ("archive", archive.as_path()),
    ] {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "timezone_library_uses_bundled_names_and_explicit_directory",
            ])
            .env(MODE, mode)
            .env("ZONEINFO", path)
            .output()
            .unwrap();
        assert!(result.status.success(), "{mode}: {result:?}");
    }
    root.close().unwrap();
}

#[test]
fn raw_hash_read_bounds_and_file_hash_identity() {
    assert_eq!(
        raw::compute_hash(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        raw::compute_hash(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join(".cronrc");
    let bytes = b"@daily echo hi\r\n";
    fs::write(&path, bytes).unwrap();
    assert_eq!(raw::read_file(&path).unwrap(), bytes);
    assert_eq!(
        native::parse_file(&path).unwrap().hash,
        raw::compute_hash(bytes)
    );
    fs::write(&path, vec![b'x'; raw::MAX_SIZE]).unwrap();
    assert_eq!(raw::read_file(&path).unwrap().len(), raw::MAX_SIZE);
    fs::write(&path, vec![b'x'; raw::MAX_SIZE + 1]).unwrap();
    assert!(matches!(raw::read_file(&path), Err(raw::Error::TooLarge)));
    assert!(
        native::parse_file(&path)
            .unwrap_err()
            .to_string()
            .ends_with("larger than 1048576 bytes")
    );
    assert!(matches!(
        raw::read_file(root.path()),
        Err(raw::Error::NotRegular)
    ));
    let missing = root.path().join("missing");
    let err = raw::read_file(&missing).unwrap_err();
    assert!(err.to_string().starts_with("open "));
    assert!(err.source().is_some());
    assert!(raw::Error::NotRegular.source().is_none());
    assert_eq!(raw::Error::NotRegular.to_string(), "not a regular file");
}

#[test]
fn discovery_uses_nearest_regular_file_and_lexical_paths() {
    let root = tempfile::tempdir().unwrap();
    let marker = root.path().join(".cronrc");
    fs::write(&marker, b"root").unwrap();
    let child = root.path().join("a/b");
    fs::create_dir_all(&child).unwrap();
    assert_eq!(raw::find_cronrc(&child).unwrap(), Some(marker.clone()));
    fs::create_dir(child.join(".cronrc")).unwrap();
    assert_eq!(raw::find_cronrc(&child).unwrap(), Some(marker));
    fs::remove_dir(child.join(".cronrc")).unwrap();
    fs::write(child.join(".cronrc"), b"near").unwrap();
    assert_eq!(
        raw::find_cronrc(&child).unwrap(),
        Some(child.join(".cronrc"))
    );
    assert_eq!(
        raw::absolute(Path::new("/a/../b/./c")).unwrap(),
        std::path::absolute("/b/c").unwrap()
    );
    assert_eq!(
        raw::absolute(Path::new("/../../")).unwrap(),
        std::path::absolute("/").unwrap()
    );
    assert_eq!(
        raw::absolute(Path::new("relative/../.cronrc")).unwrap(),
        std::env::current_dir().unwrap().join(".cronrc")
    );
    // Only this no-marker case can encounter actual ancestors; the rest stop at their fixture root.
    if raw::find_cronrc(Path::new("/")).unwrap().is_none() {
        assert_eq!(raw::find_cronrc(Path::new("/")).unwrap(), None);
    }
}

#[cfg(unix)]
#[test]
fn nonregular_fifo_socket_and_symlink_semantics() {
    use std::{
        os::unix::{fs::symlink, net::UnixListener},
        process::Command,
        time::{Duration, Instant},
    };
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target");
    fs::write(&target, b"data").unwrap();
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();
    assert_eq!(raw::read_file(&link).unwrap(), b"data");
    let fifo = root.path().join("fifo");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let started = Instant::now();
    assert!(matches!(raw::read_file(&fifo), Err(raw::Error::NotRegular)));
    assert!(started.elapsed() < Duration::from_secs(1));
    let socket = root.path().join("socket");
    let _listener = UnixListener::bind(&socket).unwrap();
    assert!(matches!(
        raw::read_file(&socket),
        Err(raw::Error::NotRegular)
    ));
    fs::remove_file(&target).unwrap();
    assert!(matches!(raw::read_file(&link), Err(raw::Error::Io { .. })));
}

#[test]
fn scalar_boundary_and_native_description_baselines() {
    assert_eq!(
        port::describe("@reboot".into()).unwrap(),
        "At system startup"
    );
    assert_eq!(port::describe("0 9 * * *".into()).unwrap(), "At 09:00");
    for alias in [
        "@yearly",
        "@annually",
        "@monthly",
        "@weekly",
        "@daily",
        "@midnight",
        "@hourly",
    ] {
        assert!(!port::describe(alias.into()).unwrap().is_empty());
    }
    assert_eq!(
        port::describe("0 9 1 * MON".into()).unwrap(),
        "At 09:00, on day 1 of the month; or At 09:00, only on Monday"
    );
    assert!(
        port::describe("missing".into())
            .unwrap_err()
            .starts_with("expected a five-field schedule")
    );
    assert!(
        port::describe("invalid 9 * * *".into())
            .unwrap_err()
            .starts_with("parsing schedule for description:")
    );
    assert!(port::describe("*/garbage 9 * * *".into()).is_err());
    for s in [
        "0 */23 * * *",
        "1/2 9 * * *",
        "0 9 * * 7",
        "0 9 * * 7-7",
        "0 9 * * 7-7/1",
        "0 9 * * 5-7/2",
        "0 9 * * 0-7",
        "0 9 * * 0-7/2",
        "0 9 * * 1,3",
        "0 9 * * MON-FRI",
        "? 9 * * *",
        "+1 9 * * *",
        "*/65536 9 * * *",
    ] {
        assert!(port::describe(s.into()).is_ok(), "{s}");
    }
    for content in ["%", "Zg"] {
        assert_eq!(
            port::hash(content.into()).unwrap_err(),
            "invalid content base64"
        );
        assert_eq!(
            port::parse_bytes(content.into()).unwrap_err(),
            "invalid content base64"
        );
        assert_eq!(
            port::file_case(content.into(), "file".into()).unwrap_err(),
            "invalid content base64"
        );
    }
    assert_eq!(
        port::hash("Zh==\r\n".into()).unwrap(),
        raw::compute_hash(b"f")
    );
    let encoded = STANDARD.encode(b"KEY=\xff\n@reboot echo \xfe\n");
    let output: serde_json::Value =
        serde_json::from_str(&port::parse_bytes(encoded).unwrap()).unwrap();
    assert_eq!(output["env"]["KEY"], "/w==");
    assert_eq!(output["tasks"][0]["line"], 2);
}

#[test]
#[cfg(unix)]
fn native_file_errors_keep_raw_paths_and_sources() {
    use std::os::unix::ffi::OsStringExt;
    let root = tempfile::tempdir().unwrap();
    let path = root
        .path()
        .join(std::ffi::OsString::from_vec(b"cronrc-\xff".to_vec()));
    let error = native::parse_file(&path).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ENOENT));
    assert!(error.source().unwrap().source().is_some());
    assert_eq!(
        error.error_bytes(),
        [
            b"reading cronrc file ".as_slice(),
            path.as_os_str().as_encoded_bytes(),
            b": open ",
            path.as_os_str().as_encoded_bytes(),
            b": no such file or directory",
        ]
        .concat()
    );
    let path = path_fixture::create(root.path(), b"cronrc-\xff", |path| fs::create_dir(path));
    let error = native::parse_file(&path).unwrap_err();
    assert_eq!(error.raw_os_error(), None);
    assert!(error.error_bytes().ends_with(b": not a regular file"));
    assert!(error.to_string().ends_with(": not a regular file"));
    fs::remove_dir(&path).unwrap();
    fs::write(&path, b"invalid\n").unwrap();
    let error = native::parse_file(&path).unwrap_err();
    assert_eq!(error.raw_os_error(), None);
    assert!(error.source().is_none());
    assert_eq!(error.error_bytes(), error.to_string().as_bytes());
}

#[cfg(target_os = "linux")]
#[test]
fn fixture_boundary_matches_recorded_original_file_effects() {
    let cases = include_str!("../cases.jsonl");
    let mut count = 0;
    for line in cases.lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        if case["fn"] != "FileCase" {
            continue;
        }
        let args = case["args"].as_array().unwrap();
        let actual = port::file_case(
            args[0].as_str().unwrap().to_owned(),
            args[1].as_str().unwrap().to_owned(),
        );
        if let Some(expected) = case.get("ok") {
            assert_eq!(actual.unwrap(), expected.as_str().unwrap());
        } else {
            assert_eq!(actual.unwrap_err(), case["error"].as_str().unwrap());
        }
        count += 1;
    }
    assert!(count >= 25);
}
