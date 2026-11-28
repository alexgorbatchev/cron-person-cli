//! Go history's persisted schema, including ordered fields and byte replacement.
use crate::history::{Error, GoString, Result, Run, Time};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::value::RawValue;
use std::fmt;

fn string(value: &GoString) -> String {
    let mut out = String::from("\"");
    for part in value.0.utf8_chunks() {
        for ch in part.valid().chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                    out.push_str(&format!("\\u{:04x}", ch as u32))
                }
                c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        for _ in part.invalid() {
            out.push_str("\\ufffd");
        }
    }
    out.push('"');
    out
}
fn object(fields: Vec<(&str, String)>) -> Vec<u8> {
    format!(
        "{{\n{}\n}}",
        fields
            .into_iter()
            .map(|(name, value)| format!("  \"{name}\": {value}"))
            .collect::<Vec<_>>()
            .join(",\n")
    )
    .into_bytes()
}
pub(crate) fn encode_task(dir: &GoString, command: &GoString) -> Vec<u8> {
    object(vec![("dir", string(dir)), ("command", string(command))])
}
pub(crate) fn encode_run(run: &Run) -> Result<Vec<u8>> {
    let mut fields = vec![
        ("id", string(&run.id)),
        ("task_id", string(&run.task_id)),
        ("dir", string(&run.dir)),
        ("command", string(&run.command)),
        ("trigger", string(&run.trigger)),
        ("status", string(&run.status)),
        ("started_at", encode_time(&run.started_at)?),
    ];
    if !run.finished_at.is_zero() {
        fields.push(("finished_at", encode_time(&run.finished_at)?));
    }
    if let Some(code) = run.exit_code {
        fields.push(("exit_code", code.to_string()));
    }
    if !run.error.is_empty() {
        fields.push(("error", string(&run.error)));
    }
    if !run.warnings.is_empty() {
        fields.push((
            "warnings",
            format!(
                "[\n{}\n  ]",
                run.warnings
                    .iter()
                    .map(|w| format!("    {}", string(w)))
                    .collect::<Vec<_>>()
                    .join(",\n")
            ),
        ));
    }
    if run.truncated {
        fields.push(("truncated", "true".into()));
    }
    Ok(object(fields))
}
fn encode_time(time: &Time) -> Result<String> {
    if !(0..=9999).contains(&time.year()) {
        return Err(Error::new(
            "json: error calling MarshalJSON for type time.Time: Time.MarshalJSON: year outside of range [0,9999]",
        ));
    }
    if time.offset.unsigned_abs() >= 86400 {
        return Err(Error::new(
            "json: error calling MarshalJSON for type time.Time: Time.MarshalJSON: timezone hour outside of range [0,23]",
        ));
    }
    Ok(string(&time.format().into()))
}

struct Fields(Vec<(String, Box<RawValue>)>);
impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Fields;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Fields, M::Error> {
                let mut fields = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    fields.push(entry);
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(Object)
    }
}
fn text(bytes: &[u8]) -> String {
    let mut out = GoString(bytes.to_vec()).text().into_bytes();
    let mut i = 0;
    let mut quoted = false;
    while i < out.len() {
        if out[i] == b'"' {
            quoted = !quoted;
        } else if quoted && out[i] == b'\\' {
            let unit = hex(&out, i);
            if let Some(unit) = unit {
                if (0xd800..=0xdbff).contains(&unit)
                    && hex(&out, i + 6).is_some_and(|u| (0xdc00..=0xdfff).contains(&u))
                {
                    i += 12;
                    continue;
                }
                if (0xd800..=0xdfff).contains(&unit) {
                    out[i + 2..i + 6].copy_from_slice(b"fffd");
                }
                i += 6;
                continue;
            }
            i += 1;
        }
        i += 1;
    }
    String::from_utf8(out).expect("valid UTF-8 replacement")
}
fn hex(bytes: &[u8], i: usize) -> Option<u16> {
    let b = bytes.get(i..i + 6)?;
    if !b.starts_with(br"\u") {
        return None;
    }
    u16::from_str_radix(std::str::from_utf8(&b[2..]).ok()?, 16).ok()
}
fn kind(raw: &str) -> &'static str {
    match raw.as_bytes().first() {
        Some(b'"') => "string",
        Some(b'{') => "object",
        Some(b'[') => "array",
        Some(b't' | b'f') => "bool",
        Some(b'n') => "null",
        _ => "number",
    }
}
fn type_error(raw: &str, owner: &str, field: &str, target: &str) -> Error {
    let value = if target == "int" && kind(raw) == "number" {
        format!("number {raw}")
    } else {
        kind(raw).into()
    };
    Error::new(if field.is_empty() {
        format!("json: cannot unmarshal {value} into Go value of type history.{owner}")
    } else {
        format!(
            "json: cannot unmarshal {value} into Go struct field {owner}.{field} of type {target}"
        )
    })
}
fn fields(bytes: &[u8], owner: &str) -> Result<Vec<(String, Box<RawValue>)>> {
    crate::json::validate(bytes)?;
    let text = text(bytes);
    let raw: Box<RawValue> = serde_json::from_str(&text).expect("validated JSON");
    if raw.get() == "null" {
        return Ok(Vec::new());
    }
    if kind(raw.get()) != "object" {
        return Err(type_error(raw.get(), owner, "", ""));
    }
    Ok(serde_json::from_str::<Fields>(&text)
        .expect("object already validated")
        .0)
}
fn folded(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            'ſ' => 'S',
            'K' => 'K',
            c => c.to_ascii_uppercase(),
        })
        .collect()
}
fn decode_string(raw: &str, owner: &str, field: &str) -> Result<Option<GoString>> {
    if raw == "null" {
        return Ok(None);
    }
    if kind(raw) != "string" {
        return Err(type_error(raw, owner, field, "string"));
    }
    Ok(Some(
        serde_json::from_str::<String>(raw)
            .expect("validated string")
            .into(),
    ))
}
pub(crate) fn decode_task(bytes: &[u8]) -> Result<(GoString, GoString)> {
    let mut dir = GoString::default();
    let mut command = GoString::default();
    let mut first = None;
    for (name, raw) in fields(bytes, "taskInfo")? {
        let (target, field) = match folded(&name).as_str() {
            "DIR" => (&mut dir, "dir"),
            "COMMAND" => (&mut command, "command"),
            _ => continue,
        };
        match decode_string(raw.get(), "taskInfo", field) {
            Ok(Some(value)) => *target = value,
            Ok(None) => (),
            Err(e) => {
                first.get_or_insert(e);
            }
        }
    }
    first.map_or(Ok((dir, command)), Err)
}
pub(crate) fn decode_run(bytes: &[u8]) -> Result<Run> {
    let mut run = Run::default();
    let mut first = None;
    for (name, raw) in fields(bytes, "Run")? {
        let raw = raw.get();
        let key = folded(&name);
        let string = match key.as_str() {
            "ID" => Some((&mut run.id, "id")),
            "TASK_ID" => Some((&mut run.task_id, "task_id")),
            "DIR" => Some((&mut run.dir, "dir")),
            "COMMAND" => Some((&mut run.command, "command")),
            "TRIGGER" => Some((&mut run.trigger, "trigger")),
            "STATUS" => Some((&mut run.status, "status")),
            "ERROR" => Some((&mut run.error, "error")),
            _ => None,
        };
        if let Some((target, field)) = string {
            match decode_string(raw, "Run", field) {
                Ok(Some(v)) => *target = v,
                Ok(None) => (),
                Err(mut e) => {
                    if field == "trigger" || field == "status" {
                        let target = if field == "trigger" {
                            "history.Trigger"
                        } else {
                            "history.Status"
                        };
                        e = type_error(raw, "Run", field, target);
                    }
                    first.get_or_insert(e);
                }
            }
            continue;
        }
        match key.as_str() {
            "STARTED_AT" | "FINISHED_AT" => {
                if raw == "null" {
                    continue;
                }
                if kind(raw) != "string" {
                    return Err(Error::new("Time.UnmarshalJSON: input is not a JSON string"));
                }
                // Go time.Time.UnmarshalJSON deliberately does not unescape.
                let time = Time::parse(&raw[1..raw.len() - 1])?;
                if key == "STARTED_AT" {
                    run.started_at = time;
                } else {
                    run.finished_at = time;
                }
            }
            "EXIT_CODE" => {
                if raw == "null" {
                    run.exit_code = None;
                    continue;
                }
                match raw.parse::<i64>() {
                    Ok(n) => run.exit_code = Some(n),
                    Err(_) => {
                        first.get_or_insert_with(|| type_error(raw, "Run", "exit_code", "int"));
                    }
                }
            }
            "TRUNCATED" => {
                if raw == "true" {
                    run.truncated = true;
                } else if raw == "false" {
                    run.truncated = false;
                } else if raw != "null" {
                    first.get_or_insert_with(|| type_error(raw, "Run", "truncated", "bool"));
                }
            }
            "WARNINGS" => {
                if raw == "null" {
                    run.warnings.clear();
                    continue;
                }
                if kind(raw) != "array" {
                    first.get_or_insert_with(|| type_error(raw, "Run", "warnings", "[]string"));
                    continue;
                }
                let values: Vec<Box<RawValue>> =
                    serde_json::from_str(raw).expect("validated array");
                let mut warnings = Vec::new();
                for v in values {
                    match decode_string(v.get(), "Run", "warnings") {
                        Ok(v) => warnings.push(v.unwrap_or_default()),
                        Err(e) => {
                            warnings.push(GoString::default());
                            first.get_or_insert(e);
                        }
                    }
                }
                run.warnings = warnings;
            }
            _ => (),
        }
    }
    first.map_or(Ok(run), Err)
}
