//! Dashboard-specific JSON and query policies around the shared Go diagnostics.
use crate::dashboard::{Reply, response};
use config_rs::port::json;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

#[derive(Default, Serialize)]
pub(crate) struct Document {
    pub dir: String,
    pub content: String,
    pub revision: String,
    pub status: String,
}

pub(crate) fn encode(value: &impl Serialize) -> Result<Reply, Vec<u8>> {
    let text = serde_json::to_string(value).map_err(|e| e.to_string().into_bytes())?;
    let text = text
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(response(
        200,
        "application/json",
        [text.as_bytes(), b"\n"].concat(),
    ))
}
pub(crate) fn complete(bytes: &[u8]) -> bool {
    let (text, _) = json::text(bytes);
    serde_json::Deserializer::from_str(&text)
        .into_iter::<Box<RawValue>>()
        .next()
        .is_some_and(|result| match result {
            Ok(_) => true,
            Err(error) => !error.is_eof(),
        })
}
pub(crate) fn decode(bytes: &[u8]) -> Result<Document, Vec<u8>> {
    let (text, offsets) = json::text(bytes);
    let first = serde_json::Deserializer::from_str(&text)
        .into_iter::<Box<RawValue>>()
        .next()
        .ok_or_else(|| b"EOF".to_vec())?;
    let raw = first.map_err(|e| {
        json::syntax(&e, &text, bytes, &offsets, "main.dashboardDocument").into_bytes()
    })?;
    json::structure(raw.get().as_bytes()).map_err(String::into_bytes)?;
    if raw.get() == "null" {
        return Ok(Document::default());
    }
    if !raw.get().starts_with('{') {
        return Err(format!(
            "json: cannot unmarshal {} into Go value of type main.dashboardDocument",
            kind(raw.get())
        )
        .into_bytes());
    }
    let fields: Fields = serde_json::from_str(raw.get()).map_err(|e| e.to_string().into_bytes())?;
    let mut document = Document::default();
    let mut first_error = None;
    for (key, raw) in fields.0 {
        let key = key
            .chars()
            .map(|ch| match ch {
                'ſ' => 's',
                'K' => 'k',
                _ => ch.to_ascii_lowercase(),
            })
            .collect::<String>();
        let target = match key.as_str() {
            "dir" => &mut document.dir,
            "content" => &mut document.content,
            "revision" => &mut document.revision,
            "status" => &mut document.status,
            _ => continue,
        };
        if raw.get() == "null" {
            continue;
        }
        match serde_json::from_str::<String>(raw.get()) {
            Ok(value) => *target = value,
            Err(_) => {
                first_error.get_or_insert_with(|| format!("json: cannot unmarshal {} into Go struct field dashboardDocument.{key} of type {}", kind(raw.get()), if key == "status" { "store.DirStatus" } else { "string" }).into_bytes());
            }
        }
    }
    first_error.map_or(Ok(document), Err)
}
fn kind(raw: &str) -> &'static str {
    match raw.as_bytes().first() {
        Some(b'[') => "array",
        Some(b'{') => "object",
        Some(b'"') => "string",
        Some(b't' | b'f') => "bool",
        _ => "number",
    }
}
#[derive(Deserialize)]
struct Fields(#[serde(with = "tuple_vec_map")] Vec<(String, Box<RawValue>)>);
fn unescape(input: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut iter = input.bytes();
    while let Some(byte) = iter.next() {
        match byte {
            b'+' => bytes.push(b' '),
            b'%' => {
                let a = (iter.next()? as char).to_digit(16)?;
                let b = (iter.next()? as char).to_digit(16)?;
                bytes.push((a * 16 + b) as u8);
            }
            _ => bytes.push(byte),
        }
    }
    Some(json::text(&bytes).0)
}
pub(crate) fn query_dir(query: &str) -> String {
    for pair in query.split('&') {
        if pair.contains(';') {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if let (Some(key), Some(value)) = (unescape(key), unescape(value))
            && key == "dir"
        {
            return value;
        }
    }
    String::new()
}

/// Consume an axum reply for native characterization without a second HTTP implementation.
#[cfg(feature = "bridge")]
pub(crate) async fn bytes(reply: Reply) -> Result<(axum::http::response::Parts, Vec<u8>), String> {
    let (parts, body) = reply.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .map_err(|e| e.to_string())?;
    Ok((parts, bytes.to_vec()))
}
