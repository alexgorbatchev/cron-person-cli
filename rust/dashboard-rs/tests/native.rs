use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use dashboard_rs::dashboard::{Dashboard, Server};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    sync::Arc,
    time::Duration,
};
use store_rs::store::Store;
use tower::ServiceExt;

fn setup() -> (tempfile::TempDir, Arc<Dashboard>) {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path().join("state/allowed.json")).unwrap();
    let dashboard = Arc::new(Dashboard::new(store, "session".into()));
    (root, dashboard)
}
async fn call(
    d: &Arc<Dashboard>,
    method: &str,
    path: &str,
    body: impl Into<Body>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "localhost")
        .header("x-dashboard-token", "session")
        .body(body.into())
        .unwrap();
    let reply = d.clone().router().oneshot(request).await.unwrap();
    let (parts, body) = reply.into_parts();
    (
        parts.status,
        parts.headers,
        to_bytes(body, usize::MAX).await.unwrap().to_vec(),
    )
}
async fn read(d: &Arc<Dashboard>, dir: &std::path::Path) -> Value {
    let (code, _, bytes) = call(
        d,
        "GET",
        &format!("/api/document?dir={}", dir.display()),
        "",
    )
    .await;
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}
async fn change(d: &Arc<Dashboard>, method: &str, doc: &Value, want: u16) -> Vec<u8> {
    let (code, headers, bytes) = call(d, method, "/api/document", doc.to_string()).await;
    assert_eq!(code, want, "{}", String::from_utf8_lossy(&bytes));
    assert_eq!(headers["cache-control"], "no-store");
    bytes
}

#[tokio::test]
async fn crud_modes_and_revision_transactions() {
    let (root, d) = setup();
    let dir = root.path().join("project");
    fs::create_dir(&dir).unwrap();
    let mut doc = read(&d, &dir).await;
    assert_eq!(doc["status"], "missing_cronrc");
    doc["content"] = json!("@daily echo original\n");
    change(&d, "PUT", &doc, 200).await;
    change(&d, "PUT", &doc, 409).await;
    let path = dir.join(".cronrc");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    }
    let mut doc = read(&d, &dir).await;
    doc["status"] = json!("allowed");
    change(&d, "POST", &doc, 200).await;
    let (code, _, body) = call(&d, "GET", "/api/directories", "").await;
    assert_eq!(code, 200);
    assert_eq!(
        serde_json::from_slice::<Vec<Value>>(&body).unwrap().len(),
        1
    );
    assert_eq!(read(&d, &dir).await["status"], "allowed");
    doc["content"] = json!("@hourly echo edited\n");
    change(&d, "PUT", &doc, 200).await;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
    let mut doc = read(&d, &dir).await;
    assert_eq!(doc["status"], "changed");
    doc["status"] = json!("bad");
    change(&d, "POST", &doc, 400).await;
    doc["status"] = json!("denied");
    change(&d, "POST", &doc, 200).await;
    change(&d, "DELETE", &doc, 200).await;
    assert!(!path.exists());
    change(&d, "DELETE", &doc, 409).await;
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[tokio::test]
async fn concurrent_updates_commit_once() {
    let (root, d) = setup();
    fs::write(root.path().join(".cronrc"), "@daily echo hi\n").unwrap();
    let mut doc = read(&d, root.path()).await;
    doc["content"] = json!("@hourly echo changed\n");
    let body = doc.to_string();
    let (a, b) = tokio::join!(
        call(&d, "PUT", "/api/document", body.clone()),
        call(&d, "PUT", "/api/document", body)
    );
    let mut codes = [a.0.as_u16(), b.0.as_u16()];
    codes.sort();
    assert_eq!(codes, [200, 409]);
    assert_eq!(
        fs::read_to_string(root.path().join(".cronrc")).unwrap(),
        "@hourly echo changed\n"
    );
    assert!(!fs::read_dir(root.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".cronrc-dashboard-")
    }));
}

#[tokio::test]
async fn refusal_failures_and_no_follow() {
    let (root, d) = setup();
    let dir = root.path().join("project");
    fs::create_dir(&dir).unwrap();
    let mut doc = read(&d, &dir).await;
    doc["content"] = json!("bad schedule\n");
    change(&d, "PUT", &doc, 400).await;
    assert!(!dir.join(".cronrc").exists());
    doc["dir"] = json!(root.path().join("absent"));
    doc["content"] = json!("@daily echo ok\n");
    change(&d, "PUT", &doc, 400).await;
    #[cfg(unix)]
    {
        let target = root.path().join("target");
        fs::write(&target, "@daily echo target\n").unwrap();
        std::os::unix::fs::symlink(&target, dir.join(".cronrc")).unwrap();
        let mut doc = read(&d, &dir).await;
        doc["content"] = json!("@daily echo replace\n");
        assert_eq!(
            String::from_utf8(change(&d, "PUT", &doc, 400).await).unwrap(),
            "cronrc must be a regular file\n"
        );
        change(&d, "DELETE", &doc, 400).await;
        assert_eq!(fs::read_to_string(&target).unwrap(), "@daily echo target\n");
        fs::remove_file(dir.join(".cronrc")).unwrap();
    }
    fs::create_dir(dir.join(".cronrc")).unwrap();
    let (code, _, _) = call(
        &d,
        "GET",
        &format!("/api/document?dir={}", dir.display()),
        "",
    )
    .await;
    assert_eq!(code, 200);
    fs::remove_dir(dir.join(".cronrc")).unwrap();
    fs::write(dir.join(".cronrc"), "@daily echo ok\n").unwrap();
    let mut doc = read(&d, &dir).await;
    doc["status"] = json!("allowed");
    change(&d, "POST", &doc, 200).await;
    fs::remove_file(root.path().join("state/allowed.json")).unwrap();
    fs::create_dir(root.path().join("state/allowed.json")).unwrap();
    change(&d, "POST", &doc, 400).await;
    change(&d, "DELETE", &doc, 400).await;
    assert!(dir.join(".cronrc").exists());
}

#[tokio::test]
async fn json_queries_limits_and_security() {
    let (root, d) = setup();
    for (body, message) in [
        ("", "EOF"),
        ("{", "unexpected EOF"),
        ("null", "directory must be absolute"),
        (
            "01",
            "json: cannot unmarshal number into Go value of type main.dashboardDocument",
        ),
        (
            "{\"status\":42}",
            "json: cannot unmarshal number into Go struct field dashboardDocument.status of type store.DirStatus",
        ),
        (
            "{\"dir\":true,\"DIR\":\"/x\"}",
            "json: cannot unmarshal bool into Go struct field dashboardDocument.dir of type string",
        ),
    ] {
        let (code, _, bytes) = call(&d, "PUT", "/api/document", body).await;
        assert_eq!(code, 400);
        assert_eq!(String::from_utf8(bytes).unwrap(), format!("{message}\n"));
    }
    for path in [
        "/api/document?dir=bad;bad&dir=%2Fmissing",
        "/api/document?dir=%ZZ&dir=%2Fmissing",
        "/api/document?%64ir=%2Fmissing",
        "/api/document?dir=relative&dir=%2Fmissing",
        "/api/document?dir=a+b",
    ] {
        let _ = call(&d, "GET", path, "").await;
    }
    let large = " ".repeat((1 << 20) + 1) + "{}";
    let (code, _, bytes) = call(&d, "PUT", "/api/document", large).await;
    assert_eq!(code, 400);
    assert_eq!(bytes, b"http: request body too large\n");
    let (code, _, bytes) = call(
        &d,
        "PUT",
        "/api/document",
        format!("{{}} {}", " ".repeat((1 << 20) + 1)),
    )
    .await;
    assert_eq!(code, 400);
    assert_eq!(bytes, b"directory must be absolute\n");
    for (token, origin, want) in [
        ("", "", 401),
        ("wrong", "", 401),
        ("session", "https://foreign", 403),
        ("session", "http://localhost", 200),
    ] {
        let req = Request::builder()
            .uri("/api/directories")
            .header("host", "localhost")
            .header("x-dashboard-token", token)
            .header("origin", origin)
            .body(Body::empty())
            .unwrap();
        let response = d.clone().router().oneshot(req).await.unwrap();
        assert_eq!(response.status(), want);
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert!(
            response.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("frame-ancestors 'none'")
        );
    }
    fs::write(root.path().join(".cronrc"), b"# <>&\n@daily echo hi\n").unwrap();
    let (_, _, bytes) = call(
        &d,
        "GET",
        &format!("/api/document?dir={}", root.path().display()),
        "",
    )
    .await;
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("\\u003c\\u003e\\u0026")
    );
}

#[tokio::test]
async fn static_if_range_only_restricts_get_and_head() {
    let (_, dashboard) = setup();
    let index = include_bytes!("../../../cmd/cron-person/dashboard-assets/index.html");
    for method in ["GET", "HEAD", "POST", "PUT", "DELETE"] {
        let request = Request::builder()
            .method(method)
            .uri("/")
            .header("range", "bytes=0-1")
            .header("if-range", "\"different\"")
            .body(Body::empty())
            .unwrap();
        let reply = dashboard.clone().router().oneshot(request).await.unwrap();
        let restricted = matches!(method, "GET" | "HEAD");
        assert_eq!(
            reply.status(),
            if restricted { 200 } else { 206 },
            "{method}"
        );
        assert_eq!(reply.headers()["accept-ranges"], "bytes");
        if restricted {
            assert!(!reply.headers().contains_key("content-range"));
        } else {
            assert_eq!(
                reply.headers()["content-range"],
                format!("bytes 0-1/{}", index.len())
            );
        }
        let body = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
        let expected = match method {
            "HEAD" => &[][..],
            "GET" => &index[..],
            _ => &index[..2],
        };
        assert_eq!(&body[..], expected, "{method}");
    }
}

#[tokio::test]
async fn static_headers_ranges_and_paths() {
    let (_, d) = setup();
    for (path, want) in [
        ("/", 200),
        ("/THIRD_PARTY_NOTICES.txt", 200),
        ("/missing", 404),
        ("/index.html", 301),
        ("/api", 307),
        ("/a/../", 307),
        ("//", 307),
    ] {
        let (code, headers, _) = call(&d, "GET", path, "").await;
        assert_eq!(code, want);
        assert_eq!(headers["referrer-policy"], "no-referrer");
    }
    let (code, _, body) = call(&d, "HEAD", "/", "").await;
    assert_eq!(code, 200);
    assert!(body.is_empty());
    for (name, value, want) in [
        ("range", "bytes=0-2", 206),
        ("range", "bytes=-2", 206),
        ("range", "bytes=999999999-", 416),
        ("range", "bad", 416),
        ("range", "bytes=9-1", 416),
        ("if-match", "\"no\"", 412),
        ("if-none-match", "*", 304),
        ("if-none-match", "bad", 200),
        ("if-none-match", "W/\"other\", *", 304),
        ("if-none-match", "\"a b\"", 200),
        ("if-none-match", "\"unterminated", 200),
        ("range", "bytes=", 200),
        ("range", "bytes=0-", 206),
        ("range", "bytes=a-b", 416),
        ("range", "bytes=0-b", 416),
        ("range", "bytes=-a", 416),
        ("range", "bytes=--0", 416),
        ("range", "bytes=9223372036854775808-", 416),
        ("range", "bytes=0-9223372036854775808", 416),
    ] {
        let req = Request::builder()
            .uri("/")
            .header(name, value)
            .body(Body::empty())
            .unwrap();
        let response = d.clone().router().oneshot(req).await.unwrap();
        assert_eq!(response.status(), want);
    }
    let request = Request::builder()
        .uri("/")
        .header("range", "bytes=0-1,4-5")
        .body(Body::empty())
        .unwrap();
    let reply = d.clone().router().oneshot(request).await.unwrap();
    assert_eq!(reply.status(), 206);
    let boundary = reply.headers()["content-type"]
        .to_str()
        .unwrap()
        .strip_prefix("multipart/byteranges; boundary=")
        .unwrap()
        .to_owned();
    assert_eq!(boundary.len(), 60);
    let bytes = to_bytes(reply.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("Content-Range: bytes 0-1/"));
    assert!(text.contains("Content-Range: bytes 4-5/"));
    assert!(text.ends_with(&format!("--{boundary}--\r\n")));
}

#[tokio::test]
async fn current_bundle_assets_are_embedded_and_served() {
    let (_root, d) = setup();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../cmd/cron-person/dashboard-assets");
    let index = fs::read_to_string(directory.join("index.html")).unwrap();
    let (code, _, body) = call(&d, "GET", "/", "").await;
    assert_eq!(code, 200);
    assert_eq!(body, index.as_bytes());
    let mut referenced = 0;
    for fragment in index.split('"') {
        if let Some(name) = fragment.strip_prefix("./") {
            let mime = if name.ends_with(".js") {
                "text/javascript; charset=utf-8"
            } else if name.ends_with(".css") {
                "text/css; charset=utf-8"
            } else {
                continue;
            };
            let path = format!("/{name}");
            let expected = fs::read(directory.join(name)).unwrap();
            let (code, headers, body) = call(&d, "GET", &path, "").await;
            assert_eq!(code, 200, "{path}");
            assert_eq!(headers["content-type"], mime);
            assert_eq!(body, expected, "{path}");
            let (code, headers, body) = call(&d, "HEAD", &path, "").await;
            assert_eq!(code, 200);
            assert_eq!(headers["content-length"], expected.len().to_string());
            assert!(body.is_empty());
            referenced += 1;
        }
    }
    assert!(
        referenced >= 2,
        "index must reference both JavaScript and CSS"
    );
}

fn network(address: std::net::SocketAddr, path: &str) -> String {
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    out
}
#[tokio::test]
async fn native_listener_token_shutdown_and_bind_failure() {
    let root = tempfile::tempdir().unwrap();
    let server = Server::bind(Store::new(root.path().join("allowed.json")).unwrap(), 0)
        .await
        .unwrap();
    let addr = server.local_addr().unwrap();
    struct Failure(bool);
    impl Write for Failure {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.0 {
                Err(std::io::ErrorKind::BrokenPipe.into())
            } else {
                Ok(bytes.len())
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    assert!(server.write_url(&mut Failure(true)).is_err());
    assert!(server.write_url(&mut Failure(false)).is_err());
    let mut output = Vec::new();
    server.write_url(&mut output).unwrap();
    assert_eq!(
        String::from_utf8(output).unwrap(),
        format!("url: {}\n", server.url())
    );
    assert!(addr.ip().is_loopback());
    let token = server.url().split('#').nth(1).unwrap();
    assert_eq!(token.len(), 32);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
    );
    assert!(
        Server::bind(
            Store::new(root.path().join("other.json")).unwrap(),
            addr.port()
        )
        .await
        .is_err()
    );
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(server.serve(async {
        let _ = stopping.await;
    }));
    let result = tokio::task::spawn_blocking(move || network(addr, "/"))
        .await
        .unwrap();
    assert!(result.starts_with("HTTP/1.1 200"));
    assert!(result.contains("cron-person dashboard"));
    let idle = tokio::net::TcpStream::connect(addr).await.unwrap();
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    drop(idle);
    assert!(std::net::TcpStream::connect(addr).is_err());
}
