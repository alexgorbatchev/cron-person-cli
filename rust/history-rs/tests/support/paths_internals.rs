use super::*;
#[test]
fn filepath_contract() {
    for (input, expected) in [
        ("", "runs"),
        ("/", "/runs"),
        ("a/../b/file", "b/runs"),
        ("a/", "a/runs"),
        ("a//b", "a/runs"),
        ("../../file", "../../runs"),
    ] {
        assert_eq!(store_bytes(input.as_bytes(), false), expected.as_bytes());
    }
    for (input, expected) in [
        (r"C:foo", r"C:runs"),
        (r"C:\foo", r"C:\runs"),
        (r"C:", r"C:runs"),
        (r"\\host\share", r"\\host\share\runs"),
        (r"\\host\share\file", r"\\host\share\runs"),
        (r"\\?\C:\file", r"\\?\C:\runs"),
        (r"a\..\c:foo\file", r".\c:foo\runs"),
        (r"\a\..\??\file", r"\.\??\runs"),
    ] {
        assert_eq!(
            store_bytes(input.as_bytes(), true),
            expected.as_bytes(),
            "{input}"
        );
    }
    for (parts, expected) in [
        (vec!["a", "/b", "../c"], "a/c"),
        (vec!["", ""], ""),
        (vec!["/", "../b"], "/b"),
    ] {
        assert_eq!(
            join_bytes(
                &parts
                    .iter()
                    .map(|s| s.as_bytes().to_vec())
                    .collect::<Vec<_>>(),
                false
            ),
            expected.as_bytes()
        );
    }
    for (parts, expected) in [
        (vec![r"C:", "f"], r"C:f"),
        (vec![r"C:", r"\f"], r"C:\f"),
        (vec![r"\", "host", "share"], r"\host\share"),
        (vec![r"\", "??", "a"], r"\.\??\a"),
        (vec![r"\\host\share", r"\f"], r"\\host\share\f"),
    ] {
        assert_eq!(
            join_bytes(
                &parts
                    .iter()
                    .map(|s| s.as_bytes().to_vec())
                    .collect::<Vec<_>>(),
                true
            ),
            expected.as_bytes()
        );
    }
}
