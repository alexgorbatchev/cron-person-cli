use super::*;

#[test]
fn redirects_reject_invalid_iris_before_forwarding_credentials() {
    for invalid in ["http://[", ":missing-scheme"] {
        assert!(redirect_location(invalid, "/asset").is_err());
        assert!(redirect_location("https://example.test/", invalid).is_err());
        assert!(redirect_authorized(invalid, "https://example.test/").is_err());
        assert!(redirect_authorized("https://example.test/", invalid).is_err());
        assert!(redirect_referer(invalid, "https://example.test/").is_err());
        assert!(redirect_referer("https://example.test/", invalid).is_err());
    }
    assert!(!redirect_authorized("mailto:source", "https://example.test/").unwrap());
    assert!(
        redirect_authorized(
            "https://user:secret@example.test/a",
            "https://example.test/b"
        )
        .unwrap()
    );
    assert!(
        redirect_authorized(
            "https://bücher.example/a",
            "https://xn--bcher-kva.example/b"
        )
        .unwrap()
    );
    assert!(redirect_authorized("https://example.test/", "https://child.example.test/").unwrap());
    assert!(!redirect_authorized("https://example.test/", "https://badexample.test/").unwrap());
    assert!(!redirect_authorized("https://[::1]/", "https://[::2]/").unwrap());
    assert_eq!(
        redirect_referer(
            "https://user:secret@example.test/a#fragment",
            "http://example.test/"
        )
        .unwrap(),
        None
    );
    assert_eq!(
        redirect_referer(
            "https://user:secret@example.test/a%2Fb#fragment",
            "https://example.test/"
        )
        .unwrap(),
        Some("https://example.test/a%2Fb".into())
    );
    assert_eq!(
        redirect_location("https://example.test/a/..", "b").unwrap(),
        "https://example.test/a/b"
    );
}

#[cfg(unix)]
#[test]
fn executable_statuses_preserve_signal_names_and_numeric_exit_codes() {
    use std::os::unix::process::ExitStatusExt;
    for (signal, expected) in [
        (1, "hangup"),
        (2, "interrupt"),
        (3, "quit"),
        (6, "aborted"),
        (9, "killed"),
        (11, "segmentation fault"),
        (13, "broken pipe"),
        (15, "terminated"),
        (31, "unknown signal"),
    ] {
        assert_eq!(
            exit_status(std::process::ExitStatus::from_raw(signal)),
            format!("signal: {expected}")
        );
    }
    assert_eq!(
        exit_status(std::process::ExitStatus::from_raw(7 << 8)),
        "exit status 7"
    );
}
