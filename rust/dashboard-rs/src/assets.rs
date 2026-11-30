//! Compile-embedded frontend bytes with Go FileServer's path and range contract.
//! Adapted from Go net/http; see NOTICES.md for its copyright and license.
use crate::dashboard::{Reply, error, header, response};
use axum::{
    body::Body,
    http::{HeaderValue, Request},
};
use hyper::body::Body as _;
const INDEX: &[u8] = include_bytes!("../../../cmd/cron-person/dashboard-assets/index.html");
const SCRIPT: &[u8] = include_bytes!("../../../cmd/cron-person/dashboard-assets/chunk-5m6w50kr.js");
const STYLE: &[u8] = include_bytes!("../../../cmd/cron-person/dashboard-assets/chunk-yt31657q.css");
const NOTICES: &[u8] =
    include_bytes!("../../../cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt");

pub(crate) fn canonical(path: &str, query: &str, method: &str) -> Option<Reply> {
    let mut segments = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => (),
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    let mut clean = format!("/{}", segments.join("/"));
    if clean != "/" && path.ends_with('/') {
        clean.push('/');
    }
    if clean == path && path != "/api" {
        return None;
    }
    if path == "/api" {
        clean.push('/');
    }
    if !query.is_empty() {
        clean.push('?');
        clean.push_str(query);
    }
    let body = if method == "GET" {
        format!(
            "<a href=\"{}\">Temporary Redirect</a>.\n\n",
            clean
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&#34;")
                .replace('\'', "&#39;")
        )
    } else {
        String::new()
    };
    let mut reply = response(307, "text/html; charset=utf-8", body.into_bytes());
    if !matches!(method, "GET" | "HEAD") {
        reply.headers_mut().remove("content-type");
    }
    if let Ok(location) = HeaderValue::from_str(&clean) {
        reply.headers_mut().insert("location", location);
    }
    Some(reply)
}
pub(crate) fn serve(request: &Request<Body>) -> Reply {
    let path = percent_encoding::percent_decode_str(request.uri().path()).decode_utf8_lossy();
    if path.ends_with("/index.html") {
        let mut location = "./".to_string();
        if let Some(query) = request.uri().query() {
            location.push('?');
            location.push_str(query);
        }
        let mut reply = response(301, "", Vec::new());
        reply.headers_mut().remove("content-type");
        if let Ok(value) = location.parse() {
            reply.headers_mut().insert("location", value);
        }
        return reply;
    }
    let file = path.trim_end_matches('/');
    let (data, mime) = match file {
        "" => (INDEX, "text/html; charset=utf-8"),
        "/chunk-5m6w50kr.js" => (SCRIPT, "text/javascript; charset=utf-8"),
        "/chunk-yt31657q.css" => (STYLE, "text/css; charset=utf-8"),
        "/THIRD_PARTY_NOTICES.txt" => (NOTICES, "text/plain; charset=utf-8"),
        _ => return error(404, b"404 page not found"),
    };
    if !file.is_empty() && path.ends_with('/') {
        let mut r = response(301, "", Vec::new());
        r.headers_mut().remove("content-type");
        let name = file.rsplit('/').next().unwrap_or("");
        let suffix = request
            .uri()
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default();
        r.headers_mut().insert(
            "location",
            format!("../{name}{suffix}").parse().expect("valid path"),
        );
        return r;
    }
    let get = |name| header(request, name);
    let failed = !get("if-match").is_empty() && !wildcard(get("if-match"));
    let unchanged = wildcard(get("if-none-match"));
    let mut reply = if failed || unchanged {
        let code = if !failed && matches!(request.method().as_str(), "GET" | "HEAD") {
            304
        } else {
            412
        };
        let mut r = response(code, "", Vec::new());
        r.headers_mut().remove("content-type");
        r
    } else if !get("range").is_empty()
        && (get("if-range").is_empty() || !matches!(request.method().as_str(), "GET" | "HEAD"))
    {
        match ranges(get("range"), data.len()) {
            Ok(values) if values.len() == 1 => {
                let (start, end) = values[0];
                let mut r = response(206, mime, data[start..end].to_vec());
                // INFALLIBLE: generated decimal ASCII range.
                r.headers_mut().insert(
                    "content-range",
                    format!("bytes {start}-{}/{size}", end - 1, size = data.len())
                        .parse()
                        .expect("valid range"),
                );
                r
            }
            Ok(values) if values.len() > 1 => multipart(&values, data, mime),
            Ok(_) => response(200, mime, data.to_vec()),
            Err(message) => {
                let mut r = error(416, message.as_bytes());
                if message == "invalid range: failed to overlap" {
                    r.headers_mut().insert(
                        "content-range",
                        format!("bytes */{}", data.len())
                            .parse()
                            .expect("valid size"),
                    );
                }
                r
            }
        }
    } else {
        response(200, mime, data.to_vec())
    };
    if reply.status().is_success() {
        reply
            .headers_mut()
            .insert("accept-ranges", HeaderValue::from_static("bytes"));
    }
    if request.method() == "HEAD" {
        let length = reply.body().size_hint().exact().unwrap_or(0);
        *reply.body_mut() = Body::empty();
        reply.headers_mut().insert("content-length", length.into());
    }
    reply
}
fn ranges(header: &str, size: usize) -> Result<Vec<(usize, usize)>, &'static str> {
    let header = header.strip_prefix("bytes=").ok_or("invalid range")?;
    if header.bytes().filter(|b| *b == b',').count() >= 200 {
        return Ok(Vec::new());
    }
    let mut ranges = Vec::new();
    let mut overlap = false;
    let number = |value: &str| {
        value
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .map(|n| n as usize)
            .ok_or("invalid range")
    };
    for part in header.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (start, end) = part.split_once('-').ok_or("invalid range")?;
        let (start, end) = if start.is_empty() {
            if end.trim().starts_with('-') {
                return Err("invalid range");
            }
            let n = number(end)?;
            (size.saturating_sub(n), size)
        } else {
            let start = number(start)?;
            if start >= size {
                overlap = true;
                continue;
            }
            let end = if end.trim().is_empty() {
                size
            } else {
                number(end)?.saturating_add(1).min(size)
            };
            if start >= end {
                return Err("invalid range");
            }
            (start, end)
        };
        ranges.push((start, end));
    }
    if ranges.iter().map(|(a, b)| b - a).sum::<usize>() > size {
        return Ok(Vec::new());
    }
    if overlap && ranges.is_empty() {
        Err("invalid range: failed to overlap")
    } else {
        Ok(ranges)
    }
}

fn wildcard(mut value: &str) -> bool {
    loop {
        value = value.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if value.starts_with('*') {
            return true;
        }
        value = value.strip_prefix("W/").unwrap_or(value);
        let Some(rest) = value.strip_prefix('"') else {
            return false;
        };
        let Some(end) = rest.find('"') else {
            return false;
        };
        if rest[..end].bytes().any(|c| c < 0x21 || c == 0x7f) {
            return false;
        }
        value = &rest[end + 1..];
    }
}

fn multipart(ranges: &[(usize, usize)], data: &[u8], mime: &str) -> Reply {
    let mut random = [0; 30];
    if getrandom::fill(&mut random).is_err() {
        return error(500, b"cannot generate multipart boundary");
    }
    let boundary = data_encoding::HEXLOWER.encode(&random);
    let mut bytes = Vec::new();
    for &(start, end) in ranges {
        bytes.extend_from_slice(format!("--{boundary}\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Type: {mime}\r\n\r\n", end.saturating_sub(1), data.len()).as_bytes());
        bytes.extend_from_slice(&data[start..end]);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    response(
        206,
        &format!("multipart/byteranges; boundary={boundary}"),
        bytes,
    )
}
