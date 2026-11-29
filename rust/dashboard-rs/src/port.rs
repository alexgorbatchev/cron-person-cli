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
            let replace = |s: &str| s.replace("{dir}", &dir.to_string_lossy());
            let mut request = Request::builder()
                .method(input.method.as_str())
                .uri(replace(&input.path))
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
                .body(Body::from(replace(&input.body)))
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
                body: String::from_utf8_lossy(&bytes)
                    .replace(&root.path().to_string_lossy().to_string(), "[ROOT]"),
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
