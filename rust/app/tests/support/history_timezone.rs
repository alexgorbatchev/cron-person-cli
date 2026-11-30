//! Real Go time comparisons. Every Local observation runs in a fresh process.
use go_timezone_rs as timezone;

use history_rs::history::Time;
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

// Shared with the end-to-end CLI fixtures so the same byte-level cases exercise
// both the lookup boundary and the actual history/log consumers.
#[path = "history_tzif.rs"]
mod tzif;

fn oracle() -> PathBuf {
    std::env::var_os("HISTORY_TIMEZONE_GO_REFERENCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../bin/cron-person-timezone-go-reference")
        })
}

fn original(
    root: &Path,
    request: &Value,
    tz: Option<&OsStr>,
    goroot: Option<&OsStr>,
) -> io::Result<Value> {
    let input = root.join("request.json");
    fs::write(&input, serde_json::to_vec(request)?)?;
    let mut command = Command::new(oracle());
    command.stdin(fs::File::open(input)?).env_remove("ZONEINFO");
    if let Some(tz) = tz {
        command.env("TZ", tz);
    } else {
        command.env_remove("TZ");
    }
    if let Some(root) = goroot {
        command.env("GOROOT", root);
    } else {
        command.env_remove("GOROOT");
    }
    let result = command.output()?;
    assert!(result.status.success(), "Go oracle: {:?}", result);
    assert!(
        result.stderr.is_empty(),
        "Go oracle stderr: {:?}",
        result.stderr
    );
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn formatted(location: &timezone::Location, request: &Value) -> io::Result<Value> {
    let mut rows = Vec::new();
    let mut lookups = Vec::new();
    for text in request["timestamps"]
        .as_array()
        .ok_or_else(|| io::Error::other("timestamps"))?
    {
        let time = Time::parse(text.as_str().ok_or_else(|| io::Error::other("timestamp"))?)
            .map_err(io::Error::other)?;
        rows.push(super::format(&time, location));
        if request["lookup"] == true {
            lookups.push(lookup(location, &time)?);
        }
    }
    let mut result = json!({"valid": true, "formatted": rows});
    if !lookups.is_empty() {
        result["lookups"] = json!(lookups);
    }
    Ok(result)
}

fn lookup(location: &timezone::Location, time: &Time) -> io::Result<Value> {
    // Parse only the calendar and numeric offset: no second timezone decoder.
    let text = time.format();
    let civil = chrono::NaiveDateTime::parse_from_str(&text[..19], "%Y-%m-%dT%H:%M:%S")
        .map_err(io::Error::other)?;
    let offset = if text.ends_with('Z') {
        0
    } else {
        let tail = &text[text.len() - 6..];
        let hours: i64 = tail[1..3].parse().map_err(io::Error::other)?;
        let minutes: i64 = tail[4..6].parse().map_err(io::Error::other)?;
        (hours * 3600 + minutes * 60) * if tail.starts_with('-') { -1 } else { 1 }
    };
    let info = location.lookup(civil.and_utc().timestamp() - offset);
    Ok(json!({"offset":info.offset_seconds(), "name":info.abbreviation()}))
}

#[test]
fn permissive_decoder_and_posix_boundaries_match_real_go() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    for (label, bytes) in tzif::cases() {
        let request = json!({"data": bytes, "timestamps": tzif::dates(), "lookup":true});
        let expected = original(root.path(), &request, Some(OsStr::new("UTC")), None)?;
        let actual = match timezone::Location::from_tzif(&bytes) {
            Some(zone) => formatted(&zone, &request)?,
            None => json!({"valid":false, "formatted":null}),
        };
        assert_eq!(actual, expected, "TZif case: {label}");
    }
    Ok(())
}

// Test-only child protocol. No product environment variables or public API.
#[test]
fn local_probe_child() -> io::Result<()> {
    let Some(input) = std::env::var_os("HISTORY_TIMEZONE_REQUEST") else {
        return Ok(());
    };
    let request: Value = serde_json::from_slice(&fs::read(input)?)?;
    let location = super::local();
    let mut rows = Vec::new();
    let mut lookups = Vec::new();
    for (index, text) in request["timestamps"]
        .as_array()
        .ok_or_else(|| io::Error::other("timestamps"))?
        .iter()
        .enumerate()
    {
        let time = Time::parse(text.as_str().ok_or_else(|| io::Error::other("timestamp"))?)
            .map_err(io::Error::other)?;
        rows.push(super::format(&time, location));
        if request["lookup"] == true {
            lookups.push(lookup(location, &time)?);
        }
        if index == 0
            && let Some(tz) = request["change_tz"].as_str()
        {
            // SAFETY: fresh single-test child (--test-threads=1), no concurrent
            // application workers, foreign calls or other environment readers.
            unsafe {
                std::env::set_var("TZ", tz);
            }
        }
        assert!(std::ptr::eq(location, super::local()));
    }
    let output = std::env::var_os("HISTORY_TIMEZONE_RESPONSE")
        .ok_or_else(|| io::Error::other("response path"))?;
    let mut result = json!({"valid":true,"formatted":rows});
    if !lookups.is_empty() {
        result["lookups"] = json!(lookups);
    }
    fs::write(output, serde_json::to_vec(&result)?)
}

fn compare_local(
    root: &Path,
    request: &Value,
    tz: Option<&OsStr>,
    goroot: Option<&OsStr>,
) -> io::Result<Value> {
    let mut request = request.clone();
    request["lookup"] = json!(true);
    let expected = original(root, &request, tz, goroot)?;
    let input = root.join("request.json");
    let output = root.join("response.json");
    fs::write(&input, serde_json::to_vec(&request)?)?;
    let mut child = Command::new(std::env::current_exe()?);
    // Rust's harness omits the crate prefix from module_path!(). Keep the
    // fresh-process protocol attached to this same-crate unit-test module.
    let probe = concat!(module_path!(), "::local_probe_child")
        .split_once("::")
        .ok_or_else(|| io::Error::other("qualified probe test name"))?
        .1;
    child
        .args(["--exact", probe, "--test-threads=1"])
        .env("HISTORY_TIMEZONE_REQUEST", input)
        .env("HISTORY_TIMEZONE_RESPONSE", &output)
        .env("ZONEINFO", root.join("ignored-zoneinfo"))
        .stdin(Stdio::null());
    if let Some(tz) = tz {
        child.env("TZ", tz);
    } else {
        child.env_remove("TZ");
    }
    if let Some(root) = goroot {
        child.env("GOROOT", root);
    } else {
        child.env_remove("GOROOT");
    }
    let result = child.output()?;
    assert!(result.status.success(), "native Local child: {result:?}");
    let actual: Value = serde_json::from_slice(&fs::read(output)?)?;
    assert_eq!(actual, expected, "Local TZ={tz:?}, GOROOT={goroot:?}");
    Ok(actual)
}

#[test]
fn actual_platform_local_selection_and_first_use_match_real_go() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let request = json!({"local":true,"timestamps":tzif::dates(),"change_tz":"Pacific/Honolulu"});
    for tz in [
        None,
        Some(""),
        Some(":"),
        Some("UTC"),
        Some("FOO3"),
        Some("../UTC"),
        Some(":Asia/Kathmandu"),
        Some("America/New_York"),
        Some("missing-local-zone"),
    ] {
        compare_local(root.path(), &request, tz.map(OsStr::new), None)?;
    }
    compare_local(
        root.path(),
        &request,
        Some(OsStr::new("Europe/Paris")),
        Some(OsStr::new("")),
    )?;
    let path = root.path().join("custom-ñ");
    fs::write(&path, tzif::fixed(3601, b"RAW-\xff", 2))?;
    compare_local(root.path(), &request, Some(path.as_os_str()), None)?;
    let colon = format!(":{}", path.display());
    compare_local(root.path(), &request, Some(OsStr::new(&colon)), None)?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut traversal = b"../../../../../../../../../../../../../../../../".to_vec();
        traversal.extend_from_slice(path.as_os_str().as_bytes());
        let observed = compare_local(
            root.path(),
            &request,
            Some(OsStr::from_bytes(&traversal)),
            None,
        )?;
        let first = observed["formatted"][0]
            .as_array()
            .ok_or_else(|| io::Error::other("raw row"))?;
        assert!(first.ends_with(&[
            json!(b'R'),
            json!(b'A'),
            json!(b'W'),
            json!(b'-'),
            json!(255)
        ]));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn stored_goroot_zip_fallback_and_rejected_compression_match_real_go() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let directory = root.path().join("lib/time");
    fs::create_dir_all(&directory)?;
    let request = json!({"local":true,"timestamps":tzif::dates()});
    // This name cannot collide with an installed zone. The absolute failed-file
    // lookup also reaches GOROOT under Go's internal Local loader.
    for name in [
        "cron-person-fixture/local",
        "/missing/cron-person-fixture-local",
    ] {
        for method in [0, 8] {
            fs::write(
                directory.join("zoneinfo.zip"),
                tzif::zip(name.as_bytes(), &tzif::fixed(3601, b"ZIP", 2), method),
            )?;
            let observed = compare_local(
                root.path(),
                &request,
                Some(OsStr::new(name)),
                Some(root.path().as_os_str()),
            )?;
            let first = observed["formatted"][0]
                .as_array()
                .ok_or_else(|| io::Error::other("formatted row"))?;
            assert_eq!(
                first.ends_with(&[json!(b'Z'), json!(b'I'), json!(b'P')]),
                method == 0
            );
        }
    }
    let name = "cron-person-fixture/corrupt-zip";
    let valid = tzif::zip(name.as_bytes(), &tzif::fixed(7200, b"VALID\0", 0), 0);
    let mut variants = vec![Vec::new(), valid[..20].to_vec(), valid.clone()];
    // Go requires the EOCD exactly 22 bytes from EOF and rejects central/local
    // method mismatches. It deliberately ignores CRCs for stored zone entries.
    variants[2].push(0);
    let mut mismatch = valid.clone();
    mismatch[8..10].copy_from_slice(&8_u16.to_le_bytes());
    variants.push(mismatch);
    for data in variants {
        fs::write(directory.join("zoneinfo.zip"), data)?;
        compare_local(
            root.path(),
            &request,
            Some(OsStr::new(name)),
            Some(root.path().as_os_str()),
        )?;
    }
    let oversized = root.path().join("oversized-local-file");
    fs::File::create(&oversized)?.set_len((10 << 20) + 1)?;
    use std::os::unix::ffi::OsStrExt;
    fs::write(
        directory.join("zoneinfo.zip"),
        tzif::zip(
            oversized.as_os_str().as_bytes(),
            &tzif::fixed(7200, b"LARGE\0", 0),
            0,
        ),
    )?;
    let observed = compare_local(
        root.path(),
        &request,
        Some(oversized.as_os_str()),
        Some(root.path().as_os_str()),
    )?;
    let first = observed["formatted"][0]
        .as_array()
        .ok_or_else(|| io::Error::other("large row"))?;
    assert!(first.ends_with(&[
        json!(b'L'),
        json!(b'A'),
        json!(b'R'),
        json!(b'G'),
        json!(b'E')
    ]));
    Ok(())
}
