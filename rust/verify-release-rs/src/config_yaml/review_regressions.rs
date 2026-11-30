//! Source-derived regressions; validate against actual yaml.v3 before acceptance.
use super::*;

#[test]
fn explicit_null_scalar_still_resolves_and_tagged_collections_still_dispatch() {
    // yaml.v3 decode.go:406,502,565 and resolve.go:126.
    assert_eq!(
        decode(b"project_name: !!null bad\nbuilds: [{binary: demo}]\n").unwrap_err(),
        "yaml: cannot decode !!str `bad` as a !!null"
    );
    // Run 46517160688's exact seven null-tag cases are retained in the
    // existing 94-input corpus. Assert the decode boundary here; the loader
    // subsequently refuses the two-build case using its existing validation.
    let root = decode(b"!!null {project_name: p, builds: [{}]}\n").unwrap();
    assert_eq!(root.project_name, "p");
    assert_eq!(root.builds.len(), 1);
    assert_eq!(
        decode(b"project_name: !!null {x: y}\nbuilds: [{}]\n").unwrap_err(),
        "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!null `` into string"
    );
    let two = decode(b"project_name: p\nbuilds: [!!null {binary: ignored}, {}]\n").unwrap();
    assert_eq!(two.builds.len(), 2);
    assert_eq!(two.builds[0].binary, "ignored");
    assert_eq!(
        decode(b"project_name: p\nbuilds: !!null {binary: ignored}\n").unwrap_err(),
        format!("yaml: unmarshal errors:\n  line 2: cannot unmarshal !!null `` into []{BUILD}")
    );
    assert_eq!(
        decode(b"project_name: p\nbuilds: [{goos: !!null {x: y}}]\n").unwrap_err(),
        "yaml: unmarshal errors:\n  line 2: cannot unmarshal !!null `` into []string"
    );
    let config = decode(b"!!null {project_name: !!binary /w==, builds: !!null [!!null {binary: demo, goos: !!null [linux, null]}]}\n").unwrap();
    assert_eq!(config.project_name.as_bytes(), b"\xff");
    assert_eq!(config.builds.len(), 1);
    assert_eq!(config.builds[0].binary, "demo");
    assert_eq!(
        config.builds[0].goos.as_deref(),
        Some(["linux".into()].as_slice())
    );
    assert_eq!(
        decode(b"!!null {project_name: p, project_name: q}\n").unwrap_err(),
        "yaml: unmarshal errors:\n  line 1: mapping key \"project_name\" already defined at line 1"
    );
    assert_eq!(
        decode(b"!!null [project_name, p]\n").unwrap_err(),
        "yaml: unmarshal errors:\n  line 1: cannot unmarshal !!null `` into main.goreleaserConfig"
    );
}

#[test]
fn scanner_lookahead_precedes_version_policy_and_preserves_directive_marks() {
    // Actual paired Go observations in run46524615678 retain these errors.
    // scannerc.go:657 fetches two tokens ahead before parserc.go:1190.
    assert_eq!(
        decode(b"%YAML 1.2\nproject_name: p\nbuilds: [{}]\n").unwrap_err(),
        "yaml: line 2: mapping values are not allowed in this context"
    );
    assert_eq!(
        decode(b"%TAG !e! tag:example.org,2026:\n%YAML 1.2\n---\nproject_name: p\nbuilds: [{}]\n")
            .unwrap_err(),
        "yaml: line 1: found incompatible YAML document"
    );
    assert_eq!(
        decode(b"%YAML 1.2\n%INVALID\n").unwrap_err(),
        "yaml: line 2: found unknown directive name"
    );
}

#[test]
fn earlier_duplicate_directives_win_over_later_incompatible_versions() {
    assert_eq!(
        decode(b"%YAML 1.1\n%YAML 1.2\n---\n").unwrap_err(),
        "yaml: line 1: found duplicate %YAML directive"
    );
    assert_eq!(
        decode(b"%TAG !e! tag:one:\n%TAG !e! tag:two:\n%YAML 1.2\n---\n").unwrap_err(),
        "yaml: line 1: found duplicate %TAG directive"
    );
}

#[test]
fn scanner_uses_the_parser_reader_for_utf16_and_ignores_later_documents() {
    let source = "%TAG !e! tag:example.org,2026:\n%YAML 1.2\nproject_name: p\n";
    for little in [false, true] {
        let mut raw = if little {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for unit in source.encode_utf16() {
            raw.extend_from_slice(&if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        assert_eq!(
            decode(&raw).unwrap_err(),
            "yaml: line 3: mapping values are not allowed in this context"
        );
    }
    assert_eq!(
        decode(b"project_name: first\nbuilds: [{}]\n...\n%YAML 1.2\n---\n[unterminated")
            .unwrap()
            .project_name,
        "first"
    );
}
