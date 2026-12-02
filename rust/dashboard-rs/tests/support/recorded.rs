//! Genuine characterization of the native handler.
use crate::{dashboard::Dashboard, document};
use axum::{body::Body, http::Request};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, sync::Arc};
use store_rs::store::Store;
use tower::ServiceExt;
fn failure(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn json_string_contents(value: &str) -> Result<String, serde_json::Error> {
    let quoted = serde_json::to_string(value)?;
    Ok(quoted[1..quoted.len() - 1].into())
}

fn fixture_body(body: &str, directory: &str) -> Result<String, serde_json::Error> {
    Ok(body.replace("{dir}", &json_string_contents(directory)?))
}

fn normalize_body(body: &str, root: &str) -> Result<String, serde_json::Error> {
    let mut normalized = body.to_owned();
    for suffix in ["/project/.cronrc", "/project", "/allowed.json", ""] {
        let path = format!(
            "{root}{}",
            suffix.replace('/', std::path::MAIN_SEPARATOR_STR)
        );
        let replacement = format!("[ROOT]{suffix}");
        normalized = normalized
            .replace(&json_string_contents(&path)?, &replacement)
            .replace(&path, &replacement);
    }
    Ok(normalized)
}

#[derive(Deserialize)]
struct Spec {
    content: String,
    requests: Vec<Input>,
}
#[derive(Deserialize)]
struct Input {
    method: String,
    path: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}
#[derive(Serialize)]
struct Output {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

/// The same real Dashboard router used by the network server.
pub fn scenario(input: String) -> Result<String, String> {
    let spec: Spec = serde_json::from_str(&input).map_err(|e| {
        if e.is_eof() {
            "unexpected end of JSON input".into()
        } else {
            e.to_string()
        }
    })?;
    let root = tempfile::Builder::new()
        .prefix("dashboard-native-rust-")
        .tempdir()
        .map_err(failure)?;
    let dir = root.path().join("project");
    fs::create_dir(&dir).map_err(failure)?;
    fs::write(dir.join(".cronrc"), spec.content).map_err(failure)?;
    let store = Store::new(root.path().join("allowed.json")).map_err(failure)?;
    let router = Arc::new(Dashboard::new(store, "session".into())).router();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failure)?;
    runtime.block_on(async {
        let mut outputs = Vec::new();
        for input in spec.requests {
            let directory = dir.to_string_lossy();
            let query = percent_encoding::utf8_percent_encode(
                &directory,
                percent_encoding::NON_ALPHANUMERIC,
            );
            let mut request = Request::builder()
                .method(input.method.as_str())
                .uri(input.path.replace("{dir}", &query.to_string()))
                .header("host", "localhost");
            request = request.header(
                "x-dashboard-token",
                if input.token == "valid" {
                    "session"
                } else {
                    &input.token
                },
            );
            for (name, value) in input.headers {
                request = request.header(name, value);
            }
            request = request.header(
                "origin",
                if input.origin == "same" {
                    "http://localhost"
                } else {
                    &input.origin
                },
            );
            let request = request
                .body(Body::from(
                    fixture_body(&input.body, &directory).map_err(failure)?,
                ))
                .map_err(failure)?;
            let reply = router
                .clone()
                .oneshot(request)
                .await
                .unwrap_or_else(|e| match e {});
            let (parts, bytes) = document::bytes(reply).await?;
            let mut headers = BTreeMap::new();
            for name in [
                "content-type",
                "cache-control",
                "content-security-policy",
                "referrer-policy",
                "x-content-type-options",
                "location",
                "accept-ranges",
                "content-range",
            ] {
                if let Some(value) = parts.headers.get(name) {
                    headers.insert(name.into(), value.to_str().map_err(failure)?.into());
                }
            }
            outputs.push(Output {
                status: parts.status.as_u16(),
                headers,
                body: normalize_body(
                    &String::from_utf8_lossy(&bytes),
                    &root.path().to_string_lossy(),
                )
                .map_err(failure)?,
            });
        }
        serde_json::to_string(&outputs)
            .map(|s| {
                s.replace('&', "\\u0026")
                    .replace('<', "\\u003c")
                    .replace('>', "\\u003e")
                    .replace('\u{2028}', "\\u2028")
                    .replace('\u{2029}', "\\u2029")
            })
            .map_err(failure)
    })
}

#[cfg(test)]
mod tests {
    use super::{fixture_body, normalize_body};

    #[test]
    fn fixture_paths_survive_json_and_response_normalization() {
        for directory in [
            r#"C:\Users\fixture\project"#,
            "/tmp/a\"b",
            "/tmp/é",
            "/tmp/a&b",
        ] {
            let body = fixture_body(r#"{"dir":"{dir}"}"#, directory).unwrap();
            let value: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(value["dir"], directory);
            assert_eq!(
                normalize_body(&body, directory).unwrap(),
                r#"{"dir":"[ROOT]"}"#
            );
            assert_eq!(normalize_body(directory, directory).unwrap(), "[ROOT]");
            let file = std::path::Path::new(directory)
                .join("project")
                .join(".cronrc");
            let file = serde_json::to_string(&file.to_string_lossy()).unwrap();
            assert_eq!(
                normalize_body(&file, directory).unwrap(),
                r#""[ROOT]/project/.cronrc""#
            );
        }
    }
}

#[test]
fn recorded_real_handler() {
    for line in include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/cases.jsonl")).lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let actual = scenario(case["args"][0].as_str().unwrap().into());
        if let Some(error) = case["error"].as_str() {
            assert_eq!(actual.unwrap_err(), error);
        } else {
            let input: Spec = serde_json::from_str(case["args"][0].as_str().unwrap()).unwrap();
            let expected = case["ok"].as_str().unwrap();
            if input.requests.iter().any(|request| request.path == "/") {
                // The UI is intentionally editable. Preserve the recorded HTTP
                // contract while taking representation bytes from the current bundle.
                let mut expected: serde_json::Value = serde_json::from_str(expected).unwrap();
                let index = include_str!("../../../../cmd/cron-person/dashboard-assets/index.html");
                for (request, reply) in input.requests.iter().zip(expected.as_array_mut().unwrap())
                {
                    if request.path != "/" {
                        continue;
                    }
                    match reply["status"].as_u64().unwrap() {
                        200 if request.method != "HEAD" => reply["body"] = index.into(),
                        206 => {
                            // These are the four ranges in the immutable recording.
                            // Refuse additional inputs until their expectations are defined.
                            let (start, end) = match request.headers["Range"].as_str() {
                                "bytes=0-8" => (0, 9),
                                "bytes=0-1" => (0, 2),
                                "bytes=-12" => (index.len() - 12, index.len()),
                                "bytes=-0" => (index.len(), index.len()),
                                range => panic!("uncharacterized recorded range: {range}"),
                            };
                            reply["headers"]["content-range"] =
                                format!("bytes {start}-{}/{}", end - 1, index.len()).into();
                            if request.method != "HEAD" {
                                reply["body"] = index[start..end].into();
                            }
                        }
                        416 if reply["headers"].get("content-range").is_some() => {
                            reply["headers"]["content-range"] =
                                format!("bytes */{}", index.len()).into();
                        }
                        _ => {}
                    }
                }
                let actual: serde_json::Value = serde_json::from_str(&actual.unwrap()).unwrap();
                assert_eq!(actual, expected, "{}", case["args"]);
            } else {
                assert_eq!(actual.unwrap(), expected, "{}", case["args"]);
            }
        }
    }
}

#[test]
fn invalid_fixture_and_request_are_errors() {
    assert_eq!(
        scenario("{".into()).unwrap_err(),
        "unexpected end of JSON input"
    );
    let input = r#"{"content":"", "requests":[{"method":"bad\nmethod","path":"/"}]}"#;
    assert!(scenario(input.into()).is_err());
}
