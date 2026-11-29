#[cfg(feature = "bridge")]
#[test]
fn recorded_real_handler() {
    for line in include_str!("../cases.jsonl").lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let actual = dashboard_rs::port::scenario(case["args"][0].as_str().unwrap().into());
        if let Some(error) = case["error"].as_str() {
            assert_eq!(actual.unwrap_err(), error);
        } else {
            assert_eq!(
                actual.unwrap(),
                case["ok"].as_str().unwrap(),
                "{}",
                case["args"]
            );
        }
    }
}

#[cfg(feature = "bridge")]
#[test]
fn invalid_fixture_and_request_are_errors() {
    assert_eq!(
        dashboard_rs::port::scenario("{".into()).unwrap_err(),
        "unexpected end of JSON input"
    );
    let input = r#"{"content":"", "requests":[{"method":"bad\nmethod","path":"/"}]}"#;
    assert!(dashboard_rs::port::scenario(input.into()).is_err());
}
