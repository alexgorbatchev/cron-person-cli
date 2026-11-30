//! History presentation over the shared Go-compatible timezone query.
use chrono::{Datelike, Timelike};
pub(super) use go_timezone_rs::{Location, local};
use history_rs::history::Time;

pub(super) fn format(time: &Time, location: &Location) -> Vec<u8> {
    // Time's public formatter includes Go's accepted read-side +24:60 offsets.
    // INFALLIBLE: Time has already validated the calendar and numeric suffix.
    let text = time.format();
    let civil = chrono::NaiveDateTime::parse_from_str(&text[..19], "%Y-%m-%dT%H:%M:%S")
        .expect("validated history calendar");
    let offset = if text.ends_with('Z') {
        0
    } else {
        let s = &text[text.len() - 6..];
        let h: i64 = s[1..3].parse().expect("validated offset hours");
        let m: i64 = s[4..6].parse().expect("validated offset minutes");
        (h * 3600 + m * 60) * if s.starts_with('-') { -1 } else { 1 }
    };
    let seconds = civil.and_utc().timestamp() - offset;
    let zone = location.lookup(seconds);
    // INFALLIBLE: year 0..9999 plus signed-i32 seconds (or Windows minute biases)
    // fits Chrono's calendar. Never clamp to a timezone library's timestamp range.
    let local = chrono::DateTime::from_timestamp(seconds + zone.offset_seconds(), 0)
        .expect("history calendar plus local offset fits chrono");
    let mut out = format!(
        "{}{:04}-{:02}-{:02} {:02}:{:02}:{:02} ",
        if local.year() < 0 { "-" } else { "" },
        local.year().unsigned_abs(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute(),
        local.second()
    )
    .into_bytes();
    if zone.abbreviation().is_empty() {
        // Go truncates seconds toward zero before selecting the numeric sign.
        let minutes = zone.offset_seconds() / 60;
        out.extend_from_slice(
            format!(
                "{}{:02}{:02}",
                if minutes < 0 { '-' } else { '+' },
                minutes.abs() / 60,
                minutes.abs() % 60
            )
            .as_bytes(),
        );
    } else {
        out.extend_from_slice(zone.abbreviation());
    }
    out
}

#[cfg(test)]
#[path = "../../../tests/support/history_timezone.rs"]
mod tests;
