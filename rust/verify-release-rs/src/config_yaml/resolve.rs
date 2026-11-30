//! Scalar resolution from yaml.v3 resolve.go (LICENSE-YAML).
use super::tree::Node;
use crate::compat::Diagnostic;
use base64::{
    Engine,
    engine::{GeneralPurpose, GeneralPurposeConfig},
};
use time::{Date, Month};

pub(super) struct Scalar {
    pub tag: String,
    pub bytes: Vec<u8>,
    pub number: Option<Number>,
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Number {
    Int(i64),
    Uint(u64),
    Float(f64),
}
fn timestamp(text: &str) -> bool {
    let (date, clock) = text
        .split_once(['T', 't', ' '])
        .map_or((text, None), |(a, b)| (a, Some(b)));
    let mut parts = date.split('-');
    let Some(year) = parts
        .next()
        .filter(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<i32>().ok())
    else {
        return false;
    };
    let component =
        |s: &str| !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
    let Some(month) = parts
        .next()
        .filter(|s| component(s))
        .and_then(|s| s.parse::<u8>().ok())
        .and_then(|n| Month::try_from(n).ok())
    else {
        return false;
    };
    let Some(day) = parts
        .next()
        .filter(|s| component(s))
        .and_then(|s| s.parse::<u8>().ok())
    else {
        return false;
    };
    if parts.next().is_some() || Date::from_calendar_date(year, month, day).is_err() {
        return false;
    }
    let Some(clock) = clock else {
        return true;
    };
    // The space-separated layout has no zone; T/t layouts require one.
    let spaced = text.as_bytes().get(date.len()) == Some(&b' ');
    let mut rest = clock;
    for (index, limit) in [24, 60, 60].into_iter().enumerate() {
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > 2 || rest[..n].parse::<u32>().map_or(true, |v| v >= limit) {
            return false;
        }
        rest = &rest[n..];
        if index < 2 {
            let Some(tail) = rest.strip_prefix(':') else {
                return false;
            };
            rest = tail;
        }
    }
    if rest.starts_with(['.', ',']) && rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        rest = &rest[1..];
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        rest = &rest[n..];
    }
    if spaced {
        return rest.is_empty();
    }
    if rest == "Z" {
        return true;
    }
    let bytes = rest.as_bytes();
    bytes.len() == 6
        && matches!(bytes[0], b'+' | b'-')
        && bytes[3] == b':'
        && bytes[1..3]
            .iter()
            .chain(&bytes[4..6])
            .all(u8::is_ascii_digit)
        && rest[1..3].parse::<u32>().is_ok_and(|v| v <= 24)
        && rest[4..6].parse::<u32>().is_ok_and(|v| v <= 60)
}
// Keep the actual resolve.go result. ParseUint rejects either sign, and an
// explicit !!float promotes only a successfully resolved signed integer.
fn integer(text: &str) -> Option<Number> {
    let negative = text.starts_with('-');
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (digits, radix) = if let Some(s) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (s, 16)
    } else if let Some(s) = unsigned
        .strip_prefix("0b")
        .or_else(|| unsigned.strip_prefix("0B"))
    {
        (s, 2)
    } else if let Some(s) = unsigned
        .strip_prefix("0o")
        .or_else(|| unsigned.strip_prefix("0O"))
    {
        (s, 8)
    } else if unsigned.len() > 1 && unsigned.starts_with('0') {
        (&unsigned[1..], 8)
    } else {
        (unsigned, 10)
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let value = u64::from_str_radix(digits, radix).ok()?;
    if negative {
        if value == i64::MAX as u64 + 1 {
            Some(Number::Int(i64::MIN))
        } else {
            i64::try_from(value).ok().map(|n| Number::Int(-n))
        }
    } else if text.starts_with('+') && value > i64::MAX as u64 {
        None
    } else {
        Some(i64::try_from(value).map_or(Number::Uint(value), Number::Int))
    }
}
fn prefixed_integer(text: &str) -> Option<Number> {
    for (prefix, radix) in [("0b", 2), ("0o", 8)] {
        let tail = text.strip_prefix(prefix).map(str::to_owned).or_else(|| {
            text.strip_prefix('-')
                .and_then(|s| s.strip_prefix(prefix))
                .map(|s| format!("-{s}"))
        });
        if let Some(tail) = tail {
            if let Ok(value) = i64::from_str_radix(&tail, radix) {
                return Some(Number::Int(value));
            }
            if !tail.starts_with(['+', '-'])
                && let Ok(value) = u64::from_str_radix(&tail, radix)
            {
                return Some(Number::Uint(value));
            }
        }
    }
    None
}
fn implicit(text: &str, allow_timestamp: bool) -> (&'static str, Option<Number>) {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return ("!!null", None),
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => return ("!!bool", None),
        ".nan" | ".NaN" | ".NAN" => return ("!!float", Some(Number::Float(f64::NAN))),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return ("!!float", Some(Number::Float(f64::INFINITY)));
        }
        "-.inf" | "-.Inf" | "-.INF" => return ("!!float", Some(Number::Float(f64::NEG_INFINITY))),
        "<<" => return ("!!merge", None),
        _ => (),
    }
    if !text
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
    {
        return ("!!str", None);
    }
    if allow_timestamp && timestamp(text) {
        return ("!!timestamp", None);
    }
    let dot = text.starts_with('.');
    // Go's leading-dot path calls ParseFloat on the original spelling. Only
    // its digit/sign path removes every underscore before numeric parsing.
    if dot
        && text.as_bytes().iter().enumerate().any(|(i, &b)| {
            b == b'_'
                && (i == 0
                    || !text.as_bytes()[i - 1].is_ascii_digit()
                    || !text.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit))
        })
    {
        return ("!!str", None);
    }
    let plain = text.replace('_', "");
    if let Some(number) = integer(&plain) {
        return ("!!int", Some(number));
    }
    // ParseFloat accepts Inf and hexadecimal syntax that YAML's decimal float
    // regexp excludes. The character set below retains only that regexp's
    // language; Rust's parser then verifies exponent and decimal placement.
    if plain
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        && let Ok(value) = plain.parse::<f64>()
        && value.is_finite()
    {
        return ("!!float", Some(Number::Float(value)));
    }
    if !dot && let Some(number) = prefixed_integer(&plain) {
        return ("!!int", Some(number));
    }
    ("!!str", None)
}
pub(super) fn scalar(node: &Node) -> Result<Scalar, Diagnostic> {
    let tag = node.tag.as_str();
    if tag == "!!str" || node.quoted && matches!(tag, "" | "!") {
        return Ok(Scalar {
            tag: "!!str".into(),
            bytes: node.value.as_bytes().to_vec(),
            number: None,
        });
    }
    if tag == "!!binary" {
        let input: Vec<u8> = node
            .value
            .bytes()
            .filter(|&b| !matches!(b, b'\r' | b'\n'))
            .collect();
        let engine = GeneralPurpose::new(
            &base64::alphabet::STANDARD,
            GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
        );
        let bytes = engine
            .decode(input)
            .map_err(|_| Diagnostic::from("!!binary value contains invalid base64 data"))?;
        return Ok(Scalar {
            tag: tag.into(),
            bytes,
            number: None,
        });
    }
    let resolvable = matches!(
        tag,
        "" | "!" | "!!null" | "!!bool" | "!!int" | "!!float" | "!!timestamp"
    );
    if !resolvable {
        return Ok(Scalar {
            tag: tag.into(),
            bytes: node.value.as_bytes().to_vec(),
            number: None,
        });
    }
    let (resolved, number) = implicit(&node.value, matches!(tag, "" | "!" | "!!timestamp"));
    if !matches!(tag, "" | "!")
        && tag != resolved
        && !(tag == "!!float" && matches!(number, Some(Number::Int(_))))
    {
        return Err(Diagnostic::parts([
            b"cannot decode ".as_slice(),
            resolved.as_bytes(),
            b" ",
            &[96],
            node.value.as_bytes(),
            &[96],
            b" as a ",
            tag.as_bytes(),
        ]));
    }
    Ok(Scalar {
        tag: if matches!(tag, "" | "!") {
            resolved.into()
        } else {
            tag.into()
        },
        bytes: node.value.as_bytes().to_vec(),
        number: match (tag, number) {
            ("!!float", Some(Number::Int(value))) => Some(Number::Float(value as f64)),
            _ => number,
        },
    })
}
