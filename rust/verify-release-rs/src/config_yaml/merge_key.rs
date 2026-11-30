//! Temporary interface values used only by yaml.v3's merge-key bookkeeping.
//! Parsing, resolution, recursion and alias limits remain in the common decoder.
use super::resolve::{Number, Scalar};
use crate::compat;
use std::cmp::Ordering;
use time::{Date, Month};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Key {
    Null,
    String(Vec<u8>),
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(u64),
    // Go NaN keys never compare equal, including separate decodes of one alias.
    Nan(usize),
    Time(i64, u32, Location),
}
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) enum Location {
    Utc,
    Local,
    Fixed(i32),
    // A fresh non-cached Go Location is comparable by identity, not offset.
    Unique(usize),
}
#[derive(Default)]
pub(super) enum Value {
    #[default]
    Null,
    Scalar(Key, String),
    Seq(Vec<Value>),
    Map {
        strings: bool,
        entries: Vec<(Key, String, Value)>,
    },
}
impl Value {
    pub fn scalar(scalar: Scalar, serial: usize) -> Self {
        let text = String::from_utf8_lossy(&scalar.bytes);
        let (key, display) = match scalar.tag.as_str() {
            "!!null" => return Self::Null,
            "!!bool" => {
                let value = matches!(text.as_ref(), "true" | "True" | "TRUE");
                (Key::Bool(value), value.to_string())
            }
            "!!int" => {
                let (key, display) = match scalar.number {
                    Some(Number::Int(n)) => (Key::Int(n), n.to_string()),
                    Some(Number::Uint(n)) => (Key::Uint(n), format!("0x{n:x}")),
                    _ => unreachable!("resolved integer"),
                };
                (key, display)
            }
            "!!float" => {
                let value = match scalar.number {
                    Some(Number::Float(value)) => value,
                    _ => unreachable!("resolved float"),
                };
                let key = if value.is_nan() {
                    Key::Nan(serial)
                } else {
                    Key::Float(if value == 0.0 { 0 } else { value.to_bits() })
                };
                (key, float_display(value))
            }
            "!!timestamp" => timestamp(&text, serial),
            _ => (
                Key::String(scalar.bytes.clone()),
                compat::quote(&scalar.bytes),
            ),
        };
        Self::Scalar(key, display)
    }
    pub fn key(&self) -> Option<Key> {
        match self {
            Self::Null => Some(Key::Null),
            Self::Scalar(key, _) => Some(key.clone()),
            Self::Seq(_) | Self::Map { .. } => None,
        }
    }
    pub fn unhashable_type(&self) -> &'static str {
        match self {
            Self::Seq(_) => "[]interface {}",
            Self::Map { strings: true, .. } => "map[string]interface {}",
            Self::Map { strings: false, .. } => "map[interface {}]interface {}",
            _ => unreachable!("only collections are unhashable"),
        }
    }
    pub fn go_debug(&self) -> String {
        match self {
            Self::Null => "interface {}(nil)".into(),
            Self::Scalar(_, display) => display.clone(),
            Self::Seq(items) => format!(
                "[]interface {{}}{{{}}}",
                items
                    .iter()
                    .map(Value::go_debug)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Map { strings, entries } => {
                let mut entries: Vec<_> = entries.iter().collect();
                entries.sort_by(|(a, _, _), (b, _, _)| compare(a, b));
                let items = entries
                    .into_iter()
                    .map(|(_, display, value)| format!("{}:{}", display, value.go_debug()))
                    .collect::<Vec<_>>()
                    .join(", ");
                let name = if *strings {
                    "map[string]interface {}"
                } else {
                    "map[interface {}]interface {}"
                };
                format!("{name}{{{items}}}")
            }
        }
    }
}
fn float_display(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Inf"
        } else {
            "+Inf"
        }
        .into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("float exponent");
    let exponent: i32 = exponent.parse().expect("float exponent number");
    if (-4..6).contains(&exponent) {
        value.to_string()
    } else {
        format!("{mantissa}e{exponent:+03}")
    }
}
fn timestamp(text: &str, serial: usize) -> (Key, String) {
    // These are the four layouts already validated by resolve::timestamp.
    let (date, clock) = text
        .split_once(['T', 't', ' '])
        .map_or((text, None), |(d, t)| (d, Some(t)));
    let mut date_parts = date
        .split('-')
        .map(|s| s.parse::<i32>().expect("resolved date"));
    let year = date_parts.next().unwrap();
    let month = Month::try_from(date_parts.next().unwrap() as u8).unwrap();
    let day = date_parts.next().unwrap() as u8;
    let date = Date::from_calendar_date(year, month, day).unwrap();
    let (mut hour, mut minute, mut second, mut nanos, mut offset) = (0, 0, 0, 0u32, 0i32);
    let mut numeric_zone = false;
    if let Some(mut rest) = clock {
        for component in [&mut hour, &mut minute, &mut second] {
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            *component = rest[..n].parse::<i32>().unwrap();
            rest = &rest[n..];
            if rest.starts_with(':') {
                rest = &rest[1..];
            }
        }
        if rest.starts_with(['.', ',']) {
            rest = &rest[1..];
            let count = rest.bytes().take_while(u8::is_ascii_digit).count();
            for i in 0..9 {
                nanos = nanos * 10
                    + u32::from(
                        rest.as_bytes()
                            .get(i)
                            .filter(|_| i < count)
                            .map_or(0, |b| b - b'0'),
                    );
            }
            rest = &rest[count..];
        }
        if rest.starts_with(['+', '-']) {
            numeric_zone = true;
            offset = (rest[1..3].parse::<i32>().unwrap() * 3600
                + rest[4..6].parse::<i32>().unwrap() * 60)
                * if rest.starts_with('-') { -1 } else { 1 };
        }
    }
    let seconds = date.midnight().assume_utc().unix_timestamp()
        + i64::from(hour * 3600 + minute * 60 + second - offset);
    let location = if !numeric_zone {
        Location::Utc
    } else if go_timezone_rs::local().lookup(seconds).offset_seconds() == i64::from(offset) {
        Location::Local
    } else if offset % 3600 == 0 && (-12 * 3600..=14 * 3600).contains(&offset) {
        Location::Fixed(offset)
    } else {
        Location::Unique(serial)
    };
    let zone = match location {
        Location::Utc => "time.UTC",
        Location::Local => "time.Local",
        _ => "time.Location(\"\")",
    };
    let month_name = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][month as usize - 1];
    (
        Key::Time(seconds, nanos, location),
        format!(
            "time.Date({year}, time.{month_name}, {day}, {hour}, {minute}, {second}, {nanos}, {zone})"
        ),
    )
}
fn compare(a: &Key, b: &Key) -> Ordering {
    match (a, b) {
        (Key::Null, Key::Null) => Ordering::Equal,
        (Key::String(a), Key::String(b)) => a.cmp(b),
        (Key::Int(a), Key::Int(b)) => a.cmp(b),
        (Key::Uint(a), Key::Uint(b)) => a.cmp(b),
        (Key::Bool(a), Key::Bool(b)) => a.cmp(b),
        (Key::Float(a), Key::Float(b)) => f64::from_bits(*a).total_cmp(&f64::from_bits(*b)),
        (Key::Nan(_), Key::Nan(_)) => Ordering::Equal,
        (Key::Nan(_), Key::Float(_)) => Ordering::Less,
        (Key::Float(_), Key::Nan(_)) => Ordering::Greater,
        // Parsed Go times have no monotonic part: wall is nanoseconds, then
        // ext is seconds. Equal instants finally compare Location pointers.
        // Symbolic location order matches the bound observations; allocation
        // order is not an API guarantee and still needs native qualification.
        (Key::Time(a, an, al), Key::Time(b, bn, bl)) => (an, a, al).cmp(&(bn, b, bl)),
        _ => observed_type_order(a).cmp(&observed_type_order(b)),
    }
}
// Go 1.26.11 fmtsort/sort.go:130 compares reflect.Type addresses. This
// finite order is observed in both original recordings from qualification
// 46524615678, reference SHA256 4791d2347cb9f22ef5fba6ddd419a26126fc67e21ea9f10dcd6ef0d7976cb379.
// It is not lexical ordering or a Go language guarantee. A different linked
// reference must qualify the same types before this diagnostic is accepted.
fn observed_type_order(key: &Key) -> u8 {
    match key {
        Key::Null => 0,
        Key::String(_) => 1,
        Key::Uint(_) => 2,
        Key::Int(_) => 3,
        Key::Float(_) | Key::Nan(_) => 4,
        Key::Bool(_) => 5,
        Key::Time(..) => 6,
    }
}
