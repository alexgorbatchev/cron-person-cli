//! Go's RFC3339 JSON time contract. Chrono supplies calendar arithmetic only.
use crate::history::{Error, Result};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Time {
    seconds: i64,
    nanos: u32,
    pub(crate) offset: i32,
}
impl Default for Time {
    fn default() -> Self {
        Self::from_datetime(Utc.with_ymd_and_hms(1, 1, 1, 0, 0, 0).unwrap())
    }
}
impl Time {
    pub fn now() -> Self {
        Self::from_datetime(Utc::now())
    }
    pub fn from_datetime(time: DateTime<Utc>) -> Self {
        Self {
            seconds: time.timestamp(),
            nanos: time.timestamp_subsec_nanos(),
            offset: 0,
        }
    }
    pub(crate) fn utc(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(self.seconds, self.nanos).expect("represented calendar time")
    }
    fn local(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(self.seconds + i64::from(self.offset), self.nanos)
            .expect("represented local time")
    }
    pub(crate) fn year(&self) -> i32 {
        self.local().year()
    }
    pub fn is_zero(&self) -> bool {
        self.seconds == Self::default().seconds && self.nanos == 0
    }
    pub fn format(&self) -> String {
        let mut out = self.local().format("%Y-%m-%dT%H:%M:%S").to_string();
        if self.nanos != 0 {
            out.push('.');
            out.push_str(format!("{:09}", self.nanos).trim_end_matches('0'));
        }
        if self.offset == 0 {
            out.push('Z');
        } else {
            let minutes = self.offset.unsigned_abs() / 60;
            out.push_str(&format!(
                "{}{:02}:{:02}",
                if self.offset < 0 { '-' } else { '+' },
                minutes / 60,
                minutes % 60
            ));
        }
        out
    }
    pub fn add_nanos(&self, nanos: i64) -> Self {
        let mut value = Self::from_datetime(self.utc() + chrono::Duration::nanoseconds(nanos));
        value.offset = self.offset;
        value
    }
    pub fn sub_nanos(&self, other: &Self) -> i64 {
        let n = (i128::from(self.seconds) - i128::from(other.seconds)) * 1_000_000_000
            + i128::from(self.nanos)
            - i128::from(other.nanos);
        n.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut parser = Parser {
            full: text,
            rest: text,
        };
        let year = parser.number("2006", 4, 4)?;
        parser.literal("-")?;
        let month = parser.number("01", 2, 2)?;
        if !(1..=12).contains(&month) {
            return Err(parser.range("month"));
        }
        parser.literal("-")?;
        let day = parser.number("02", 2, 2)?;
        parser.literal("T")?;
        let hour = parser.number("15", 1, 2)?;
        if hour >= 24 {
            return Err(parser.range("hour"));
        }
        parser.literal(":")?;
        let minute = parser.number("04", 2, 2)?;
        if minute >= 60 {
            return Err(parser.range("minute"));
        }
        parser.literal(":")?;
        let second = parser.number("05", 2, 2)?;
        if second >= 60 {
            return Err(parser.range("second"));
        }
        let mut nanos = 0;
        if parser
            .rest
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'.' | b','))
            && parser
                .rest
                .as_bytes()
                .get(1)
                .is_some_and(u8::is_ascii_digit)
        {
            parser.rest = &parser.rest[1..];
            let digits = parser.rest.bytes().take_while(u8::is_ascii_digit).count();
            let significant = &parser.rest[..digits.min(9)];
            nanos = significant.parse::<u32>().unwrap() * 10u32.pow(9 - significant.len() as u32);
            parser.rest = &parser.rest[digits..];
        }
        let zone = parser.rest;
        let mut offset = 0;
        if parser.rest.starts_with('Z') {
            parser.rest = &parser.rest[1..];
        } else {
            if zone.len() < 6
                || !matches!(zone.as_bytes()[0], b'+' | b'-')
                || zone.as_bytes()[3] != b':'
                || !zone.as_bytes()[1..3]
                    .iter()
                    .chain(zone.as_bytes()[4..6].iter())
                    .all(u8::is_ascii_digit)
            {
                return Err(parser.bad("Z07:00", zone));
            }
            let hours = zone[1..3].parse::<i32>().unwrap();
            let minutes = zone[4..6].parse::<i32>().unwrap();
            if hours > 24 {
                return Err(parser.range("time zone offset hour"));
            }
            if minutes > 60 {
                return Err(parser.range("time zone offset minute"));
            }
            offset = (hours * 60 + minutes) * 60;
            if zone.starts_with('-') {
                offset = -offset;
            }
            parser.rest = &zone[6..];
        }
        if !parser.rest.is_empty() {
            return Err(Error::new(format!(
                "parsing time {}: extra text: {}",
                quote(text),
                quote(parser.rest)
            )));
        }
        let date = NaiveDate::from_ymd_opt(year, month as u32, day as u32)
            .ok_or_else(|| parser.range("day"))?;
        let local = date
            .and_hms_nano_opt(hour as u32, minute as u32, second as u32, nanos)
            .expect("validated clock")
            .and_utc();
        Ok(Self {
            seconds: local.timestamp() - i64::from(offset),
            nanos,
            offset,
        })
    }
}
struct Parser<'a> {
    full: &'a str,
    rest: &'a str,
}
impl Parser<'_> {
    fn bad(&self, layout: &str, value: &str) -> Error {
        Error::new(format!(
            "parsing time {} as \"2006-01-02T15:04:05Z07:00\": cannot parse {} as {}",
            quote(self.full),
            quote(value),
            quote(layout)
        ))
    }
    fn range(&self, component: &str) -> Error {
        Error::new(format!(
            "parsing time {}: {component} out of range",
            quote(self.full)
        ))
    }
    fn number(&mut self, layout: &str, min: usize, max: usize) -> Result<i32> {
        let len = self
            .rest
            .bytes()
            .take(max)
            .take_while(u8::is_ascii_digit)
            .count();
        if len < min {
            return Err(self.bad(layout, self.rest));
        }
        let result = self.rest[..len].parse().expect("bounded decimal");
        self.rest = &self.rest[len..];
        Ok(result)
    }
    fn literal(&mut self, literal: &str) -> Result<()> {
        if !self.rest.starts_with(literal) {
            return Err(self.bad(literal, self.rest));
        }
        self.rest = &self.rest[literal.len()..];
        Ok(())
    }
}
fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("string serialization")
}
