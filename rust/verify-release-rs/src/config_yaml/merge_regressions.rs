//! Actual paired yaml.v3 observations from hosted qualification 46524615678.
//! The retained observation table is copied byte-for-byte from that run.
//! Additional source-derived numeric regressions require fresh hosted evidence.
use super::*;

#[test]
fn retained_hosted_merge_and_directive_failures_keep_complete_diagnostics() {
    let cases: &[(&str, &[u8], &str)] = &[
        ("yaml-review-repair-r2-missing-document-start", b"%YAML 1.2\nproject_name: p\nbuilds: [{}]\n", "yaml: line 2: mapping values are not allowed in this context"),
        ("yaml-review-repair-r2-later-invalid-directive", b"%YAML 1.2\n%INVALID\n", "yaml: line 2: found unknown directive name"),
        ("yaml-review-repair-r3-original-trigger", b"? {x: !!binary bad!}\n: ignored\n<<: {}\nproject_name: p\nbuilds: [{}]\n", "yaml: !!binary value contains invalid base64 data"),
        ("yaml-review-repair-r3-null-collection-descendant", b"? [!!null {x: !!binary bad!}]\n: ignored\n<<: {}\nproject_name: p\nbuilds: [{}]\n", "yaml: !!binary value contains invalid base64 data"),
        ("yaml-review-repair-r3-aliased-fatal", b"a: &a !!binary bad!\n? {x: *a}\n: ignored\n<<: {}\n", "yaml: !!binary value contains invalid base64 data"),
        ("yaml-review-repair-r3-cycle", b"? {x: &a [*a]}\n: ignored\n<<: {}\n", "yaml: anchor 'a' value contains itself"),
        ("yaml-review-repair-r3-invalid-nested-merge", b"? {<<: 1}\n: ignored\n<<: {}\n", "yaml: map merge requires map or sequence of maps as the value"),
        ("yaml-review-repair-r3-alias-limit", b"a: &a [0]\nb: &b [*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a,*a]\n? [*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b,*b]\n: ignored\n<<: {}\n", "yaml: document contains excessive aliasing"),
        ("yaml-review-repair-r3-inherited-key-set", b"x: ignored\n? {x: !!binary bad!, y: !!null bad}\n: ignored\n<<: {}\n", "yaml: cannot decode !!str `bad` as a !!null"),
        ("yaml-review-repair-r3-resolved-int-identity", b"? {01: kept, <<: [{1: !!binary bad!}, {z: !!null bad}]}\n: ignored\n<<: {}\n", "yaml: cannot decode !!str `bad` as a !!null"),
        ("yaml-review-repair-r3-int-versus-string", b"? {01: kept, <<: {'1': !!binary bad!}}\n: ignored\n<<: {}\n", "yaml: !!binary value contains invalid base64 data"),
        ("yaml-review-objection-heterogeneous-invalid-key-order", b"? {outer: {? {false: a, 1: b, 1.5: c, x: d, 18446744073709551615: e, 2026-01-02: f}: ignored}}\n: ignored\n<<: {}\n", "yaml: invalid map key: map[interface {}]interface {}{\"x\":\"d\", 0xffffffffffffffff:\"e\", 1:\"b\", 1.5:\"c\", false:\"a\", time.Date(2026, time.January, 2, 0, 0, 0, 0, time.UTC):\"f\"}"),
        ("yaml-review-objection-timestamp-invalid-key-order", b"? {outer: {? {2026-01-02T01:30:00+01:30: a, 2026-01-02T02:30:00+02:30: b}: ignored}}\n: ignored\n<<: {}\n", "yaml: invalid map key: map[interface {}]interface {}{time.Date(2026, time.January, 2, 1, 30, 0, 0, time.Location(\"\")):\"a\", time.Date(2026, time.January, 2, 2, 30, 0, 0, time.Location(\"\")):\"b\"}"),
    ];
    for &(id, raw, expected) in cases {
        assert_eq!(decode(raw).unwrap_err(), expected, "{id}");
    }
}

#[test]
fn generic_merge_key_aliases_use_common_counts_and_release_active_aliases() {
    let document = Document::parse(b"a: &a !!binary bad!\n? {x: *a}\n: ignored\n<<: {}\n").unwrap();
    let mut decoder = Decoder::new(&document);
    let mut config = Config::default();
    let error = decoder
        .unmarshal(document.root.unwrap(), &mut Output::Config(&mut config))
        .unwrap_err();
    assert_eq!(error, "!!binary value contains invalid base64 data");
    assert_eq!(decoder.errors.len(), 1);
    assert_eq!(decoder.decode_count, 9);
    assert_eq!(decoder.alias_count, 1);
    assert_eq!(decoder.alias_depth, 0);
    assert!(decoder.active_aliases.is_empty());
    assert_eq!(
        decode(b"? {x: &a [*a]}\n: ignored\n<<: {}\n").unwrap_err(),
        "yaml: anchor 'a' value contains itself"
    );
}

#[test]
fn generic_merge_key_alias_expansion_keeps_the_existing_limit() {
    let mut source = String::from("a: &a [0]\nb: &b [");
    source.push_str(&std::iter::repeat_n("*a", 100).collect::<Vec<_>>().join(","));
    source.push_str("]\n? [");
    source.push_str(&std::iter::repeat_n("*b", 100).collect::<Vec<_>>().join(","));
    source.push_str("]\n: ignored\n<<: {}\n");
    assert_eq!(
        decode(source.as_bytes()).unwrap_err(),
        "yaml: document contains excessive aliasing"
    );
}

#[test]
fn generic_key_identity_keeps_types_spelling_and_go_float_equality() {
    fn key(raw: &[u8], serial: usize) -> Key {
        let doc = Document::parse(raw).unwrap();
        Value::scalar(
            resolve::scalar(&doc.nodes[doc.root.unwrap()]).unwrap(),
            serial,
        )
        .key()
        .unwrap()
    }
    assert_eq!(key(b"01", 1), key(b"1", 2));
    assert_ne!(key(b"1", 1), key(b"!!str 1", 2));
    assert_ne!(key(b"1", 1), key(b"!!float 1", 2));
    assert_eq!(key(b"!!float -0", 1), key(b"!!float 0", 2));
    let doc = Document::parse(b"!!float -0").unwrap();
    assert_eq!(
        Value::scalar(resolve::scalar(&doc.nodes[doc.root.unwrap()]).unwrap(), 1).go_debug(),
        "0"
    );
    assert_ne!(key(b".nan", 1), key(b".nan", 2));
    assert_eq!(key(b"!!binary /w==", 1), Key::String(vec![0xff]));
    assert_eq!(key(b"2026-1-2", 1), key(b"2026-01-02T00:00:00Z", 2));
}

#[test]
fn equal_instants_keep_distinct_uncached_zone_keys() {
    // Both real original replies retain both keys. time.Parse creates a new
    // unnamed Location for each non-hour offset (time/zoneinfo.go:110–136).
    let doc =
        Document::parse(b"{2026-01-02T01:30:00+01:30: a, 2026-01-02T02:30:00+02:30: b}").unwrap();
    let mut decoder = Decoder::new(&doc);
    let mut value = Value::default();
    assert!(
        decoder
            .unmarshal(doc.root.unwrap(), &mut Output::Interface(&mut value))
            .unwrap()
    );
    let Value::Map { entries, .. } = value else {
        panic!("generic map was not retained")
    };
    assert_eq!(entries.len(), 2);
    let (Key::Time(a, an, al), Key::Time(b, bn, bl)) = (&entries[0].0, &entries[1].0) else {
        panic!("timestamp key types were not retained")
    };
    assert_eq!((a, an), (b, bn));
    assert_ne!(al, bl);
}

#[test]
#[should_panic(expected = "runtime error: hash of unhashable type map[string]interface {}")]
fn merge_bookkeeping_preserves_the_unrecovered_collection_hash_boundary() {
    // yaml.v3 decode.go:960 inserts a fully decoded interface key into a Go
    // map before the merge. yaml.go:289 does not recover runtime panics.
    let _ = decode(b"? {x: valid}\n: ignored\n<<: {}\n");
}

#[test]
fn numeric_key_identity_uses_the_resolvers_actual_signed_and_float_results() {
    fn key(text: &str) -> Key {
        let doc = Document::parse(text.as_bytes()).unwrap();
        Value::scalar(resolve::scalar(&doc.nodes[doc.root.unwrap()]).unwrap(), 1)
            .key()
            .unwrap()
    }
    // Source-derived boundaries from yaml.v3 resolve.go:126–153,191–210.
    // Their complete original/candidate replies require the separate hosted
    // numeric cohort; these assertions are not replacement oracle outputs.
    for tag in ["", "!!float "] {
        assert_eq!(
            key(&format!("{tag}-9223372036854775809")),
            Key::Float(0xc3e0000000000000)
        );
        assert_eq!(
            key(&format!("{tag}+01777777777777777777777")),
            Key::Float(0x445817e7db7462f2)
        );
    }
    assert_eq!(key("-9223372036854775808"), Key::Int(i64::MIN));
    assert_eq!(key("9223372036854775807"), Key::Int(i64::MAX));
    assert_eq!(key("9223372036854775808"), Key::Uint(1 << 63));
    assert_eq!(key("18446744073709551615"), Key::Uint(u64::MAX));
    assert_eq!(key("01777777777777777777777"), Key::Uint(u64::MAX));
    assert_eq!(key("+9223372036854775808"), Key::Float(0x43e0000000000000));
    assert_ne!(key("9223372036854775808"), key("+9223372036854775808"));
    for text in [
        "!!float 9223372036854775808",
        "!!float 18446744073709551615",
    ] {
        let doc = Document::parse(text.as_bytes()).unwrap();
        assert!(resolve::scalar(&doc.nodes[doc.root.unwrap()]).is_err());
    }
    assert_eq!(key("0b+1"), Key::Int(1));
    assert_eq!(key("0o-7"), Key::Int(-7));
}

#[test]
fn numeric_merge_identity_suppresses_the_inherited_value_before_fatal_resolution() {
    for (explicit, inherited) in [
        ("-9223372036854775809", "-9223372036854775808.0"),
        ("+01777777777777777777777", "1.7777777777777778e21"),
    ] {
        for tag in ["", "!!float "] {
            let text = format!(
                "? {{{tag}{explicit}: kept, <<: [{{{inherited}: !!binary bad!}}, {{z: !!null bad}}]}}\n: ignored\n<<: {{}}\n"
            );
            // The equivalent inherited numeric key is already present. Its
            // invalid binary value must not replace the later null error.
            assert_eq!(
                decode(text.as_bytes()).unwrap_err(),
                "yaml: cannot decode !!str `bad` as a !!null",
                "{tag}{explicit}"
            );
        }
    }
}
