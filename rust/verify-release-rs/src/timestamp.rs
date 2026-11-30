//! Go 1.26.11 RFC3339 parsing diagnostics (BSD-3-Clause; LICENSE-GO).
//! Calendar arithmetic uses time; Local queries use the shared Go-compatible loader.
use crate::compat::{self, Diagnostic};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

const LAYOUT: &[u8] = b"2006-01-02T15:04:05Z07:00";

fn cannot_parse(value: &[u8], at: usize, layout: &[u8]) -> Diagnostic {
    format!(
        "parsing time {} as {}: cannot parse {} as {}",
        compat::quote(value),
        compat::quote(LAYOUT),
        compat::quote(&value[at..]),
        compat::quote(layout)
    )
    .into()
}
fn range_error(value: &[u8], component: &str) -> Diagnostic {
    format!(
        "parsing time {}: {component} out of range",
        compat::quote(value)
    )
    .into()
}
struct Parser<'a> {
    value: &'a [u8],
    at: usize,
}
impl Parser<'_> {
    fn number(&mut self, width: usize, fixed: bool, layout: &[u8]) -> Result<u32, Diagnostic> {
        let start = self.at;
        let mut number = 0;
        while self.at - start < width && self.value.get(self.at).is_some_and(u8::is_ascii_digit) {
            number = number * 10 + u32::from(self.value[self.at] - b'0');
            self.at += 1;
        }
        if self.at == start || fixed && self.at - start != width {
            return Err(cannot_parse(self.value, start, layout));
        }
        Ok(number)
    }
    fn separator(&mut self, expected: u8) -> Result<(), Diagnostic> {
        if self.value.get(self.at) != Some(&expected) {
            return Err(cannot_parse(self.value, self.at, &[expected]));
        }
        self.at += 1;
        Ok(())
    }
}

/// Input is the literal content of Time.UnmarshalJSON's quoted bytes, without
/// JSON unescaping. Invalid UTF-8 must survive into Go's quoted diagnostics.
pub(crate) fn parse_bytes(value: &[u8]) -> Result<OffsetDateTime, Diagnostic> {
    let mut p = Parser { value, at: 0 };
    let year = p.number(4, true, b"2006")? as i32;
    p.separator(b'-')?;
    let month = p.number(2, true, b"01")?;
    if !(1..=12).contains(&month) {
        return Err(range_error(value, "month"));
    }
    p.separator(b'-')?;
    let day = p.number(2, true, b"02")?;
    p.separator(b'T')?;
    let hour = p.number(2, false, b"15")?;
    if hour >= 24 {
        return Err(range_error(value, "hour"));
    }
    p.separator(b':')?;
    let minute = p.number(2, true, b"04")?;
    if minute >= 60 {
        return Err(range_error(value, "minute"));
    }
    p.separator(b':')?;
    let second = p.number(2, true, b"05")?;
    if second >= 60 {
        return Err(range_error(value, "second"));
    }
    let mut nanos = 0;
    if matches!(value.get(p.at), Some(b'.' | b','))
        && value.get(p.at + 1).is_some_and(u8::is_ascii_digit)
    {
        p.at += 1;
        let start = p.at;
        while value.get(p.at).is_some_and(u8::is_ascii_digit) {
            if p.at - start < 9 {
                nanos = nanos * 10 + u32::from(value[p.at] - b'0');
            }
            p.at += 1;
        }
        for _ in (p.at - start)..9 {
            nanos *= 10;
        }
    }
    let zone = p.at;
    let explicit_utc = value.get(p.at) == Some(&b'Z');
    let offset = if explicit_utc {
        p.at += 1;
        0
    } else {
        let tail = value
            .get(p.at..p.at + 6)
            .ok_or_else(|| cannot_parse(value, zone, b"Z07:00"))?;
        if tail[3] != b':' {
            return Err(cannot_parse(value, zone, b"Z07:00"));
        }
        let digits = |bytes: &[u8]| {
            bytes
                .iter()
                .all(u8::is_ascii_digit)
                .then(|| u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0'))
        };
        let hour = digits(&tail[1..3]);
        let minute = hour.and_then(|_| digits(&tail[4..6]));
        // Go sets minute last if both components are out of range.
        if minute.is_some_and(|n| n > 60) {
            return Err(range_error(value, "time zone offset minute"));
        }
        if hour.is_some_and(|n| n > 24) {
            return Err(range_error(value, "time zone offset hour"));
        }
        let (Some(hour), Some(minute)) = (hour, minute) else {
            return Err(cannot_parse(value, zone, b"Z07:00"));
        };
        if !matches!(tail[0], b'+' | b'-') {
            return Err(cannot_parse(value, zone, b"Z07:00"));
        }
        p.at += 6;
        (hour * 3600 + minute * 60) as i32 * if tail[0] == b'-' { -1 } else { 1 }
    };
    if p.at != value.len() {
        return Err(format!(
            "parsing time {}: extra text: {}",
            compat::quote(value),
            compat::quote(&value[p.at..])
        )
        .into());
    }
    let month = Month::try_from(month as u8).map_err(|_| range_error(value, "month"))?;
    let date =
        Date::from_calendar_date(year, month, day as u8).map_err(|_| range_error(value, "day"))?;
    let time = Time::from_hms_nano(hour as u8, minute as u8, second as u8, nanos)
        .map_err(|_| range_error(value, "second"))?;
    let offset = UtcOffset::from_whole_seconds(offset)
        .map_err(|_| range_error(value, "time zone offset hour"))?;
    let parsed = PrimitiveDateTime::new(date, time).assume_offset(offset);
    if !explicit_utc {
        // Go's numeric-offset parser consults Local here, even when the offset
        // does not match. Preserve its process-wide first-use initialization.
        let _ = go_timezone_rs::local().lookup(parsed.unix_timestamp());
    }
    Ok(parsed)
}

#[cfg(test)]
pub(crate) fn parse(value: &str) -> Result<OffsetDateTime, Diagnostic> {
    parse_bytes(value.as_bytes())
}

/// Go Time.String renders MST even for unnamed fixed offsets. Explicit Z and
/// the zero value are UTC; numeric offsets reuse Local only if it matches.
/// Keep the raw designation bytes intact through the caller's diagnostic output.
pub(crate) fn zone_suffix(time: OffsetDateTime, raw: Option<&[u8]>) -> Vec<u8> {
    zone_suffix_with(time, raw, go_timezone_rs::local)
}

fn zone_suffix_with<'a>(
    time: OffsetDateTime,
    raw: Option<&[u8]>,
    local: impl FnOnce() -> &'a go_timezone_rs::Location,
) -> Vec<u8> {
    if raw.is_none_or(|s| s.ends_with(b"Z")) {
        return b"UTC".to_vec();
    }
    let local = local().lookup(time.unix_timestamp());
    if local.offset_seconds() == i64::from(time.offset().whole_seconds())
        && !local.abbreviation().is_empty()
    {
        return local.abbreviation().to_vec();
    }
    let offset = time.offset().whole_seconds();
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.unsigned_abs();
    format!("{sign}{:02}{:02}", offset / 3600, offset / 60 % 60).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(offset: i32, name: &[u8]) -> go_timezone_rs::Location {
        let mut data = vec![0; 44];
        data[..4].copy_from_slice(b"TZif");
        data[36..40].copy_from_slice(&1u32.to_be_bytes());
        data[40..44].copy_from_slice(&((name.len() + 1) as u32).to_be_bytes());
        data.extend_from_slice(&offset.to_be_bytes());
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(name);
        data.push(0);
        go_timezone_rs::Location::from_tzif(&data).unwrap()
    }

    #[test]
    fn local_numeric_offset_reuse_preserves_raw_designations() {
        let time = parse("2026-11-30T01:04:05+01:00").unwrap();
        let location = fixed(3600, b"RAW-\xff");
        assert_eq!(
            zone_suffix_with(time, Some(b"2026-11-30T01:04:05+01:00"), || &location),
            b"RAW-\xff"
        );
        for location in [
            fixed(3600, b""),
            fixed(3601, b"WRONG"),
            fixed(i32::MAX, b"WIDE"),
        ] {
            assert_eq!(
                zone_suffix_with(time, Some(b"+01:00"), || &location),
                b"+0100"
            );
        }
        let time = parse("2026-11-30T01:04:05+24:60").unwrap();
        let location = fixed(90000, b"WIDE-\xfe");
        assert_eq!(
            zone_suffix_with(time, Some(b"+24:60"), || &location),
            b"WIDE-\xfe"
        );
    }

    #[test]
    fn explicit_utc_and_zero_never_initialize_local() {
        let time = parse("0000-01-01T00:00:00Z").unwrap();
        for raw in [None, Some(b"0000-01-01T00:00:00Z".as_slice())] {
            assert_eq!(
                zone_suffix_with(time, raw, || panic!("unexpected Local initialization")),
                b"UTC"
            );
        }
    }

    #[test]
    fn go_fallback_acceptance_and_diagnostics() {
        let parsed = parse("2026-11-30T1:04:05,123456789123+24:60").unwrap();
        assert_eq!(parsed.hour(), 1);
        assert_eq!(parsed.nanosecond(), 123456789);
        assert_eq!(parsed.offset().whole_seconds(), 25 * 3600);
        for (s, error) in [
            ("2026-02-29T01:04:05Z", "day"),
            ("2026-13-01T01:04:05Z", "month"),
            ("2026-11-30T24:04:05Z", "hour"),
            ("2026-11-30T01:60:05Z", "minute"),
            ("2016-12-31T23:59:60Z", "second"),
            ("2026-11-30T01:04:05+25:61", "time zone offset minute"),
        ] {
            assert_eq!(parse(s).unwrap_err(), range_error(s.as_bytes(), error));
        }
        assert_eq!(
            parse("2026-11-30T01:04:05Ztail").unwrap_err(),
            "parsing time \"2026-11-30T01:04:05Ztail\": extra text: \"tail\""
        );
        assert_eq!(
            parse("2026-11-30 01:04:05Z").unwrap_err(),
            cannot_parse(b"2026-11-30 01:04:05Z", 10, b"T")
        );
        assert_eq!(
            parse("2026-11-30T01:04:05z").unwrap_err(),
            cannot_parse(b"2026-11-30T01:04:05z", 19, b"Z07:00")
        );
    }
}
