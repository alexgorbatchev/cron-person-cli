#![cfg(unix)]
#[path = "support/recorded.rs"]
mod recorded;
use recorded::scenario;

#[test]
fn genuine_recordings() {
    let originals: Vec<serde_json::Value> = include_str!("../cases.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).expect("recorded JSON"))
        .collect();
    let native;
    let expected = if cfg!(target_os = "linux") {
        &originals
    } else {
        let path = std::env::var_os("CRON_PERSON_SYNC_GO_CASES")
            .expect("run through development_tests.py for fresh native Go observations");
        native = std::fs::read_to_string(path)
            .expect("fresh native Go observations")
            .lines()
            .map(|line| serde_json::from_str(line).expect("native Go JSON"))
            .collect::<Vec<serde_json::Value>>();
        assert_eq!(native.len(), originals.len(), "complete original corpus");
        &native
    };
    let mut count = 0;
    for (original, case) in originals.iter().zip(expected) {
        assert_eq!(case["args"], original["args"], "unchanged original input");
        assert_eq!(case["fn"], original["fn"], "unchanged original function");
        let input = case["args"][0].as_str().expect("scenario argument");
        let actual = scenario(input.into());
        if let Some(error) = case.get("error") {
            assert_eq!(
                actual.expect_err("recorded error"),
                error.as_str().expect("error string")
            );
        } else {
            assert_eq!(
                actual.expect("fixture executes"),
                case["ok"].as_str().expect("observation"),
                "{input}"
            );
        }
        count += 1;
    }
    assert!(count >= 233);
}

#[test]
fn fixture_errors_are_failures() {
    for input in [
        "{",
        r#"{"bin":"xx"}"#,
        r#"{"store":"xx"}"#,
        r#"{"config":"xx"}"#,
        r#"{"directories":[{"dir":"xx"}]}"#,
        r#"{"directories":[{"path":"xx"}]}"#,
        r#"{"directories":[{"dir":"61","tasks":[{"schedule":"xx"}]}]}"#,
        r#"{"directories":[{"dir":"61","tasks":[{"command":"xx"}]}]}"#,
        r#"{"operation":"sync","directories":[{"dir":"xx"}]}"#,
        r#"{"operation":"sync","directories":[{"dir":"61","content":"xx"}]}"#,
        r#"{"operation":"sync","directories":[{"dir":"61","content":"626164"}]}"#,
        r#"{"operation":"sync","directories":[{"dir":"61","content":"406461696c7920747275650a","mutation":"unknown"}]}"#,
        r#"{"operation":"sync","store_fault":"unknown"}"#,
        r#"{"operation":"sync","lock_fault":"unknown"}"#,
        r#"{"operation":"sync","existing":"xx"}"#,
        r#"{"operation":"unknown"}"#,
    ] {
        assert!(scenario(input.into()).is_err(), "{input}");
    }
}
