#[path = "support/native.rs"]
mod native_support;

#[path = "../build_version.rs"]
mod build_version;

use std::{fs, process::Command};

#[test]
fn established_versions_and_invalid_build_inputs_are_distinct() {
    assert_eq!(build_version::DEFAULT_VERSION, "0.0.1");
    for version in [
        "0.0.1",
        "1.2.3",
        "1.2.3-rc.1+build.001",
        "999.0.0-dev--0.0.0+502d304",
        "999.0.0-dev--3.14.15+abcdef01",
    ] {
        assert!(build_version::validate(version).is_ok(), "{version}");
    }
    for version in [
        "",
        "v1.2.3",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2",
        "1.2.3.4",
        "1.2.3-",
        "1.2.3-01",
        "1.2.3-a..b",
        "1.2.3+",
        "1.2.3+a+b",
        "1.2.3\ncargo::rustc-env=BAD=1",
        "1.2.3+\0tail",
        "1.2.3+é",
    ] {
        assert!(build_version::validate(version).is_err(), "{version:?}");
    }
    assert!(build_version::validate(&format!("1.2.3+{}", "a".repeat(128))).is_err());
}

#[test]
fn final_executable_identity_matches_version_and_status_without_go() {
    let fixture = tempfile::tempdir().expect("owned build identity fixture");
    let executable = env!("CARGO_BIN_EXE_cron-person");
    let fallback = fixture.path().join("fallback.log");
    let run = |args: &[&str]| {
        Command::new(executable)
            .args(args)
            .env(
                "CRON_PERSON_GO_REFERENCE",
                fixture.path().join("missing-go"),
            )
            .env("RUST_ANYTHING_FALLBACK_LOG", &fallback)
            .env_remove("RUST_ANYTHING_UNIT_HELP")
            .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
            .output()
            .expect("execute actual native build")
    };
    let version = env!("CRON_PERSON_BUILD_VERSION");
    let output = run(&["--version"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, format!("{version}\n").as_bytes());
    assert!(output.stderr.is_empty(), "{output:?}");

    let store = fixture.path().join("allowed.json");
    let config = fixture.path().join("config.json");
    fs::write(&store, b"[]").expect("empty authorization store");
    fs::write(&config, b"{}").expect("default config");
    let output = Command::new(executable)
        .arg("--store")
        .arg(&store)
        .arg("--config")
        .arg(&config)
        .arg("status")
        .env("AGENT", "1")
        .env(
            "CRON_PERSON_GO_REFERENCE",
            fixture.path().join("missing-go"),
        )
        .env("RUST_ANYTHING_FALLBACK_LOG", &fallback)
        .env_remove("RUST_ANYTHING_UNIT_INSPECTION")
        .output()
        .expect("native status with release identity");
    assert!(output.status.success(), "{output:?}");
    assert!(
        output
            .stdout
            .starts_with(format!("version: {version}\n").as_bytes())
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(native_support::receipt_is_empty(&fallback).expect("fallback receipt"));

    let bytes = fs::read(executable).expect("final linked native executable");
    let identity = format!(
        "\0cron-person-native-build-v1\0{version}\0{}\0end-cron-person-native-build\0",
        env!("CRON_PERSON_BUILD_TARGET")
    );
    assert_eq!(
        bytes
            .windows(identity.len())
            .filter(|part| *part == identity.as_bytes())
            .count(),
        1,
        "final executable must retain exactly one complete build identity"
    );
}
