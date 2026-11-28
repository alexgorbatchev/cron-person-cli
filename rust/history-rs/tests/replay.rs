#![cfg(feature = "bridge")]
use std::ffi::{CStr, CString};

#[test]
fn recorded_production_cases() {
    let cases =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/cases.jsonl")).unwrap();
    for (number, line) in cases.lines().enumerate() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let name = CString::new(case["fn"].as_str().unwrap()).unwrap();
        let request = CString::new(case["args"].to_string()).unwrap();
        // SAFETY: request is a live NUL-terminated C string, returned pointer is
        // borrowed only until the matching generated free call below.
        let response = unsafe { history_rs::rust_anything_call(name.as_ptr(), request.as_ptr()) };
        assert!(!response.is_null());
        // SAFETY: generated dispatcher returns an owned NUL-terminated C string.
        let response_json = unsafe { CStr::from_ptr(response) }
            .to_str()
            .unwrap()
            .to_owned();
        // SAFETY: the pointer came from exactly one rust_anything_call and is freed once.
        unsafe { history_rs::rust_anything_free(response) };
        let actual: serde_json::Value = serde_json::from_str(&response_json).unwrap();
        let expected = if let Some(error) = case.get("error") {
            serde_json::json!({"error":error})
        } else {
            serde_json::json!({"ok":case["ok"]})
        };
        assert_eq!(actual, expected, "case {}: {}", number + 1, line);
    }
}
