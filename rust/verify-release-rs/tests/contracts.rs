//! Native tests need no Go toolchain. Fresh paired observations run separately.
use base64::Engine;
use cron_person_verify_release::{archive, buildinfo, compat, native, verifier};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};

#[cfg(windows)]
#[test]
fn windows_filesystem_errors_preserve_go_casing_and_english_messages() {
    for (code, message) in [
        (2, "The system cannot find the file specified."),
        (3, "The system cannot find the path specified."),
        (5, "Access is denied."),
        (
            32,
            "The process cannot access the file because it is being used by another process.",
        ),
    ] {
        assert_eq!(
            compat::io_text(&std::io::Error::from_raw_os_error(code)),
            message
        );
    }
    let fixture = tempfile::tempdir().unwrap();
    let missing = fixture.path().join("missing-binary");
    let error = std::fs::read(&missing).unwrap_err();
    assert_eq!(
        compat::path_error("open", &missing, &error).as_bytes(),
        [
            b"open ".as_slice(),
            &compat::os_bytes(missing.as_os_str()),
            b": The system cannot find the file specified."
        ]
        .concat()
    );
}

fn fixtures() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures.json")).expect("generated input fixture JSON")
}
fn data(fixture: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(fixture["input"]["data"].as_str().expect("input bytes"))
        .expect("fixture base64")
}

#[test]
fn retained_r3_yaml_and_object_errors_keep_exact_bytes() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("r3_mismatches.json")).unwrap();
    assert_eq!(cases.len(), 10);
    for case in cases {
        let input = &case["input"];
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("input");
        let error = match input["op"].as_str().unwrap() {
            "config" => {
                std::fs::write(&path, input["text"].as_str().unwrap()).unwrap();
                verifier::load_config(&path).unwrap_err()
            }
            "native" => native::inspect(
                &data(&case),
                input["version"].as_str().unwrap(),
                input["os"].as_str().unwrap(),
                input["arch"].as_str().unwrap(),
            )
            .unwrap_err(),
            operation => panic!("unexpected retained operation {operation}"),
        };
        let actual = error
            .to_string()
            .replace(path.to_str().unwrap(), "<fixture>/input");
        assert_eq!(
            actual.as_bytes(),
            case["expected"]["error"].as_str().unwrap().as_bytes(),
            "{}",
            case["id"]
        );
    }
}

#[test]
fn all_native_objects_require_matching_architecture_and_identity() {
    for fixture in fixtures()
        .into_iter()
        .filter(|fixture| fixture["id"].as_str().unwrap().starts_with("native-"))
    {
        let input = &fixture["input"];
        let bytes = data(&fixture);
        let version = input["version"].as_str().unwrap();
        let os = input["os"].as_str().unwrap();
        let arch = input["arch"].as_str().unwrap();
        native::inspect(&bytes, version, os, arch).expect("six actual object layouts");
        assert!(native::inspect(&bytes, "9.9.9", os, arch).is_err());
        let other = if arch == "amd64" { "arm64" } else { "amd64" };
        assert_eq!(
            native::inspect(&bytes, version, os, other).unwrap_err(),
            format!("built for {os}/{arch}")
        );
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("binary");
        std::fs::write(&path, &bytes).unwrap();
        native::check_binary(&path, version, os, arch)
            .expect("native fallback without Go metadata");
    }
}

#[test]
fn malformed_identity_cannot_downgrade_go_evidence() {
    for fixture in fixtures()
        .into_iter()
        .filter(|fixture| fixture["id"].as_str().unwrap().starts_with("legacy-"))
    {
        let input = &fixture["input"];
        let bytes = data(&fixture);
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("binary");
        std::fs::write(&path, bytes).unwrap();
        let result =
            native::check_binary(&path, input["version"].as_str().unwrap(), "linux", "amd64");
        let id = fixture["id"].as_str().unwrap();
        if id.starts_with("legacy-inline-") || id.starts_with("legacy-pointer-") {
            result.expect(id);
        } else {
            assert!(result.is_err(), "{id}");
        }
    }
}

struct SparseReader {
    data: Vec<u8>,
    position: u64,
    size: u64,
    read: usize,
}
impl Read for SparseReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        let count = output
            .len()
            .min(self.size.saturating_sub(self.position) as usize);
        output[..count].fill(0);
        if self.position < self.data.len() as u64 {
            let start = self.position as usize;
            let copied = count.min(self.data.len() - start);
            output[..copied].copy_from_slice(&self.data[start..start + copied]);
        }
        self.position += count as u64;
        self.read += count;
        Ok(count)
    }
}
impl Seek for SparseReader {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let next = match position {
            SeekFrom::Start(value) => i128::from(value),
            SeekFrom::Current(value) => i128::from(self.position) + i128::from(value),
            SeekFrom::End(value) => i128::from(self.size) + i128::from(value),
        };
        self.position = u64::try_from(next).map_err(std::io::Error::other)?;
        Ok(self.position)
    }
}

#[test]
fn large_legacy_go_is_read_by_ranges_and_native_inspection_is_bounded() {
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture["id"] == "legacy-inline-elf")
        .unwrap();
    let mut reader = SparseReader {
        data: data(&fixture),
        position: 0,
        size: native::LIMIT as u64 + 4096,
        read: 0,
    };
    let settings = buildinfo::settings_reader(&mut reader).unwrap();
    assert_eq!(settings[b"GOOS".as_slice()], b"linux");
    assert!(
        reader.read < 1024 * 1024,
        "legacy metadata must not read the whole executable"
    );
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture["id"] == "native-linux-amd64")
        .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("large-native");
    std::fs::write(&path, data(&fixture)).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(native::LIMIT as u64 + 1)
        .unwrap();
    assert_eq!(
        native::check_binary(&path, "1.2.3+build.1", "linux", "amd64").unwrap_err(),
        "reading native build info: native executable exceeds the 256 MiB inspection limit"
    );
}

#[test]
fn archives_select_the_first_exact_member() {
    for fixture in fixtures()
        .into_iter()
        .filter(|fixture| fixture["id"].as_str().unwrap().starts_with("archive-"))
    {
        let input = &fixture["input"];
        let scratch = tempfile::tempdir().unwrap();
        let source = scratch.path().join(input["name"].as_str().unwrap());
        let destination = scratch.path().join("extracted/cron-person");
        std::fs::write(&source, data(&fixture)).unwrap();
        let result = archive::extract(&source, "cron-person", &destination);
        let id = fixture["id"].as_str().unwrap();
        if id.ends_with("-selected") {
            result.unwrap();
            assert_eq!(std::fs::read(&destination).unwrap(), b"selected\0\xff");
        } else if id.ends_with("-duplicate-first") {
            result.unwrap();
            assert_eq!(std::fs::read(&destination).unwrap(), b"first");
        } else {
            assert!(result.is_err(), "{id}");
        }
    }
}

#[test]
fn partial_source_error_keeps_bytes_and_closes_destination() {
    struct Fault(bool);
    impl Read for Fault {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            if self.0 {
                return Err(std::io::Error::other("reader failed"));
            }
            self.0 = true;
            output[..3].copy_from_slice(b"one");
            Ok(3)
        }
    }
    let scratch = tempfile::tempdir().unwrap();
    let destination = scratch.path().join("binary");
    assert_eq!(
        archive::write_executable(&destination, &mut Fault(false)).unwrap_err(),
        "reader failed"
    );
    assert_eq!(std::fs::read(&destination).unwrap(), b"one");
    std::fs::remove_file(destination).unwrap();
}

#[test]
fn checksums_preserve_scanner_and_last_duplicate_contracts() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("checksums.txt");
    std::fs::write(&source, b"one  file\r\ntwo  file\nextra  other").unwrap();
    let sums = archive::checksums(&source).unwrap();
    assert_eq!(sums[b"file".as_slice()], b"two");
    assert_eq!(sums[b"other".as_slice()], b"extra");
    std::fs::write(&source, b"malformed").unwrap();
    assert_eq!(
        archive::checksums(&source).unwrap_err(),
        "malformed checksums.txt line \"malformed\""
    );
    std::fs::write(&source, vec![b'x'; 65536]).unwrap();
    assert_eq!(
        archive::checksums(&source).unwrap_err(),
        "bufio.Scanner: token too long"
    );
    let archive::ChecksumRead::Partial { sums, error } = archive::read_checksums(&source) else {
        panic!("oversized first token must return an empty partial map");
    };
    assert!(sums.is_empty());
    assert_eq!(error, "bufio.Scanner: token too long");

    std::fs::write(
        &source,
        [b"one  file\n".as_slice(), &vec![b'x'; 65536]].concat(),
    )
    .unwrap();
    let archive::ChecksumRead::Partial { sums, error } = archive::read_checksums(&source) else {
        panic!("scanner error must retain preceding checksum entries");
    };
    assert_eq!(sums.len(), 1);
    assert_eq!(sums[b"file".as_slice()], b"one");
    assert_eq!(error, "bufio.Scanner: token too long");

    std::fs::write(&source, b"one  file\nmalformed").unwrap();
    let archive::ChecksumRead::Failed(error) = archive::read_checksums(&source) else {
        panic!("malformed line must discard preceding checksum entries");
    };
    assert_eq!(error, "malformed checksums.txt line \"malformed\"");
}

#[test]
fn valid_yaml_consumes_first_document_and_null_reaches_validation() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("config.yml");
    std::fs::write(
        &source,
        "project_name: demo\nbuilds: [{}]\n---\nproject_name: ignored\n",
    )
    .unwrap();
    let config = verifier::load_config(&source).unwrap();
    assert_eq!(config.project_name, "demo");
    assert_eq!(config.builds.len(), 1);
    for text in ["", "null"] {
        std::fs::write(&source, text).unwrap();
        assert_eq!(
            verifier::load_config(&source).unwrap_err(),
            format!(
                "{} must name the project and declare exactly one build",
                source.display()
            )
        );
    }
    std::fs::write(&source, "ProjectName: demo\nBuilds: [{}]\n").unwrap();
    assert!(
        verifier::load_config(&source).is_err(),
        "transport field names are not YAML aliases"
    );
    std::fs::write(&source, "project_name: demo\nbuilds: [{Binary: ignored}]\n").unwrap();
    assert_eq!(verifier::load_config(&source).unwrap().builds[0].binary, "");
}

#[test]
fn linker_assignments_and_raw_output_follow_go_string_contracts() {
    assert_eq!(unicode_general_category::UNICODE_VERSION, (15, 0, 0));
    assert_eq!(
        compat::injected_version("-X\u{a0}main.version=one -X=main.version=two"),
        "two"
    );
    assert_eq!(compat::trim_space(b"\xc2\xa0\xff \xe3\x80\x80"), b"\xff");
    assert_eq!(compat::quote(b"\xff\n\x00"), "\"\\xff\\n\\x00\"");
    assert_eq!(
        compat::quote("\u{a0}\u{ad}".as_bytes()),
        "\"\\u00a0\\u00ad\""
    );
    assert_eq!(compat::quote("\u{1cc00}".as_bytes()), "\"\\U0001cc00\"");
}

#[test]
fn legacy_quoted_settings_preserve_bytes_and_go_quote_errors() {
    let settings = buildinfo::parse_module("build\tkey=\"\\xff\\377\\u00ff\"\n").unwrap();
    assert_eq!(settings[b"key".as_slice()], b"\xff\xff\xc3\xbf");
    assert_eq!(
        compat::injected_version_bytes(b"-X main.version=\xff -X=main.version=\xfe"),
        b"\xfe"
    );
    assert_eq!(
        buildinfo::parse_module("build\t\"key\"\tvalue\n").unwrap_err(),
        "could not parse Go build info: line 1: unexpected character after quoted key: '\\t'"
    );
    assert!(buildinfo::parse_module("build\tkey=\"\\uD800\"\n").is_err());
}

#[cfg(unix)]
#[test]
fn raw_paths_and_nested_diagnostics_keep_original_bytes() {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join(compat::os_string(b"missing-\xff"));
    let error = native::check_binary(&path, "1.2.3", "linux", "amd64").unwrap_err();
    assert!(
        error
            .as_bytes()
            .windows(9)
            .any(|part| part == b"missing-\xff")
    );
    assert!(
        !error
            .as_bytes()
            .windows(3)
            .any(|part| part == b"\xef\xbf\xbd")
    );
    let nested = compat::joined(vec![error.clone(), error.clone()]).unwrap_err();
    assert_eq!(
        nested.as_bytes(),
        [error.as_bytes(), b"\n", error.as_bytes()].concat()
    );
}

#[test]
fn api_authorization_preserves_header_bytes_and_loopback_is_reaped() {
    assert_loopback_api_authorization(b"raw-\xff", "");
}

#[test]
fn ascii_api_authorization_reaches_loopback_and_is_reaped() {
    assert_loopback_api_authorization(b"ascii-fixture-token", "");
}

#[test]
fn raw_authorization_and_escaped_dot_paths_survive_together() {
    assert_loopback_api_authorization(b"raw-\xff", "/%2e%2e/next%5Cpart");
}

#[test]
fn header_serialization_trims_edges_after_raw_byte_validation() {
    for (token, wire) in [
        (b"token \t".as_slice(), b"Bearer token".as_slice()),
        (b" \t", b"Bearer"),
        (b"\tinside\ttoken\t", b"Bearer \tinside\ttoken"),
        (b"raw\xff \t", b"Bearer raw\xff"),
    ] {
        assert_loopback_api_authorization_as(token, "", wire);
    }
}

fn assert_loopback_api_authorization(token: &[u8], base_path: &str) {
    let wire = [b"Bearer ".as_slice(), token].concat();
    assert_loopback_api_authorization_as(token, base_path, &wire);
}

fn assert_loopback_api_authorization_as(token: &[u8], base_path: &str, wire: &[u8]) {
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stream: TcpStream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err("API request never arrived".to_owned());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(format!("accept: {error}")),
            }
        };
        stream
            .set_nonblocking(false)
            .map_err(|error| format!("restoring blocking API reads: {error}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|error| format!("setting API read timeout: {error}"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|error| format!("setting API write timeout: {error}"))?;
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            if Instant::now() >= deadline {
                return Err(format!(
                    "API request deadline after {} bytes",
                    request.len()
                ));
            }
            let mut byte = [0];
            stream.read_exact(&mut byte).map_err(|error| {
                format!("reading API request after {} bytes: {error}", request.len())
            })?;
            request.push(byte[0]);
            if request.len() >= 16384 {
                return Err("request headers exceed fixture bound".to_owned());
            }
        }
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"workflow_runs\":[]}")
            .map_err(|error| format!("writing API response: {error}"))?;
        Ok(request)
    });
    let mut stdout = Vec::new();
    let mut checker = verifier::Verifier::production(&mut stdout).unwrap();
    checker.client =
        cron_person_verify_release::transport::Client::fixture(None, Duration::from_secs(2))
            .unwrap();
    checker.api = format!("http://{address}{base_path}");
    checker.token = token.to_vec();
    let result = checker.check_workflow("v1.2.3");
    let request = server.join().expect("API fixture thread panicked");
    assert_eq!(
        result.map_err(|error| error.to_string()),
        Err("no release.yml run for tag v1.2.3".to_owned()),
        "joined API fixture result: {request:?}"
    );
    let request = request.expect("API request was not fully received");
    assert!(request.starts_with(format!("GET {base_path}/repos/alexgorbatchev/cron-person-cli/actions/workflows/release.yml/runs?branch=v1.2.3 HTTP/1.1\r\n").as_bytes()));
    let header_name = b"authorization: ";
    let expected = [header_name.as_slice(), wire, b"\r\n"].concat();
    assert!(request.windows(expected.len()).any(|part| {
        part[..header_name.len()].eq_ignore_ascii_case(header_name)
            && part[header_name.len()..] == expected[header_name.len()..]
    }));
    assert!(stdout.is_empty());
}

#[cfg(windows)]
#[test]
fn windows_os_boundaries_preserve_isolated_utf16_surrogates() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide = [0x61, 0xd800, 0x22, 0xdc00, 0xd83d, 0xde00, 0x5c];
    let value = std::ffi::OsString::from_wide(&wide);
    let bytes = b"a\xed\xa0\x80\"\xed\xb0\x80\xf0\x9f\x98\x80\\";
    assert_eq!(compat::os_bytes(&value), bytes);
    assert_eq!(
        compat::os_string(bytes).encode_wide().collect::<Vec<_>>(),
        wide
    );
    assert_eq!(
        compat::os_string(b"\xff\xe1\x80x")
            .encode_wide()
            .collect::<Vec<_>>(),
        [0xfffd, 0xfffd, 0xfffd, 0x78]
    );
}
