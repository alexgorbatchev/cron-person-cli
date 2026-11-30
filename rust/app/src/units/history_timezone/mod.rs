// Copyright 2009 The Go Authors. All rights reserved.
// BSD-3-Clause; see rust/app/NOTICES.md.
// Modified: narrow Rust translation of Go 1.26.11 time/zoneinfo*.go for
// UTC-instant lookup only. Preserve permissive decoding and raw designations.

use chrono::{Datelike, Timelike};
use history_rs::history::Time;
use std::sync::{Arc, OnceLock};

mod posix;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

fn now() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => {
            -(error.duration().as_secs() as i64) - i64::from(error.duration().subsec_nanos() != 0)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Name {
    bytes: Arc<[u8]>,
    start: usize,
    end: usize,
}

impl From<&[u8]> for Name {
    fn from(bytes: &[u8]) -> Self {
        Self {
            bytes: Arc::from(bytes),
            start: 0,
            end: bytes.len(),
        }
    }
}

impl Name {
    fn bytes(&self) -> &[u8] {
        &self.bytes[self.start..self.end]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Zone {
    name: Name,
    offset: i64,
    dst: bool,
}

#[derive(Clone)]
struct Transition {
    when: i64,
    index: usize,
}

pub(super) struct Location {
    zones: Vec<Zone>,
    transitions: Vec<Transition>,
    extension: Vec<u8>,
    cache: Option<(Zone, i64, i64)>,
}

impl Location {
    fn utc() -> Self {
        Self {
            zones: vec![Zone {
                name: b"UTC".as_slice().into(),
                offset: 0,
                dst: false,
            }],
            transitions: Vec::new(),
            extension: Vec::new(),
            cache: None,
        }
    }

    fn first(&self) -> usize {
        if !self.transitions.iter().any(|t| t.index == 0) {
            return 0;
        }
        if let Some(first) = self.transitions.first()
            && self.zones[first.index].dst
            && let Some(index) = (0..first.index).rev().find(|&i| !self.zones[i].dst)
        {
            return index;
        }
        self.zones.iter().position(|z| !z.dst).unwrap_or(0)
    }

    fn lookup(&self, seconds: i64) -> Zone {
        if let Some((zone, start, end)) = &self.cache
            && *start <= seconds
            && seconds < *end
        {
            return zone.clone();
        }
        if self.transitions.is_empty() || seconds < self.transitions[0].when {
            return self.zones[self.first()].clone();
        }
        // Keep Go's binary search even for accepted, unordered transition tables.
        let (mut lo, mut hi) = (0, self.transitions.len());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if seconds < self.transitions[mid].when {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        if lo == self.transitions.len() - 1
            && let Some((zone, _, _)) =
                posix::lookup(&self.extension, self.transitions[lo].when, seconds)
        {
            return zone;
        }
        self.zones[self.transitions[lo].index].clone()
    }

    fn initialize_cache(&mut self, seconds: i64) {
        for (i, t) in self.transitions.iter().enumerate() {
            let end = self.transitions.get(i + 1).map_or(i64::MAX, |t| t.when);
            if t.when <= seconds && seconds < end {
                self.cache = Some(if i + 1 == self.transitions.len() {
                    posix::lookup(&self.extension, t.when, seconds)
                        .unwrap_or_else(|| (self.zones[t.index].clone(), t.when, end))
                } else {
                    (self.zones[t.index].clone(), t.when, end)
                });
                break;
            }
        }
    }
}

// Every read is bounded by the supplied byte slice before allocating a table.
#[cfg(any(unix, test))]
struct Data<'a>(&'a [u8]);
#[cfg(any(unix, test))]
impl<'a> Data<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let result = self.0.get(..n)?;
        self.0 = &self.0[n..];
        Some(result)
    }
    fn counts(&mut self) -> Option<[usize; 6]> {
        let mut counts = [0; 6];
        for count in &mut counts {
            *count = u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize;
        }
        Some(counts)
    }
}

#[cfg(any(unix, test))]
pub(super) fn decode(bytes: &[u8]) -> Option<Location> {
    let mut data = Data(bytes);
    if data.take(4)? != b"TZif" {
        return None;
    }
    let version = data.take(16)?[0];
    if !matches!(version, 0 | b'2' | b'3') {
        return None;
    }
    let mut n = data.counts()?;
    let width = if version == 0 {
        4
    } else {
        let skip = n[3]
            .checked_mul(5)?
            .checked_add(n[4].checked_mul(6)?)?
            .checked_add(n[5])?
            .checked_add(n[2].checked_mul(8)?)?
            .checked_add(n[1])?
            .checked_add(n[0])?
            .checked_add(20)?;
        // Go skips the second magic/version without validating either.
        data.take(skip)?;
        n = data.counts()?;
        8
    };
    let times = data.take(n[3].checked_mul(width)?)?;
    let indices = data.take(n[3])?;
    let types = data.take(n[4].checked_mul(6)?)?;
    let names: Arc<[u8]> = Arc::from(data.take(n[5])?);
    data.take(n[2].checked_mul(width + 4)?)?;
    data.take(n[1])?;
    data.take(n[0])?;
    if n[4] == 0 {
        return None;
    }
    let mut zones = Vec::with_capacity(n[4]);
    for ty in types.as_chunks::<6>().0 {
        let label = names.get(usize::from(ty[5])..)?;
        if label.is_empty() {
            return None;
        }
        zones.push(Zone {
            offset: i64::from(i32::from_be_bytes(ty[..4].try_into().ok()?)),
            dst: ty[4] != 0,
            // Go's strings share the designation table. Keep that bound rather
            // than copying a potentially long suffix for every type record.
            name: Name {
                bytes: Arc::clone(&names),
                start: usize::from(ty[5]),
                end: usize::from(ty[5]) + label.iter().position(|&b| b == 0).unwrap_or(label.len()),
            },
        });
    }
    let mut transitions = Vec::with_capacity(n[3].max(1));
    for (time, &index) in times.chunks_exact(width).zip(indices) {
        let index = usize::from(index);
        if index >= zones.len() {
            return None;
        }
        transitions.push(Transition {
            when: if width == 4 {
                i64::from(i32::from_be_bytes(time.try_into().ok()?))
            } else {
                i64::from_be_bytes(time.try_into().ok()?)
            },
            index,
        });
    }
    if transitions.is_empty() {
        transitions.push(Transition {
            when: i64::MIN,
            index: 0,
        });
    }
    let rest = data.0;
    let extension = if rest.len() > 2 && rest[0] == b'\n' && rest[rest.len() - 1] == b'\n' {
        rest[1..rest.len() - 1].to_vec()
    } else {
        Vec::new()
    };
    let mut location = Location {
        zones,
        transitions,
        extension,
        cache: None,
    };
    location.initialize_cache(now());
    Some(location)
}

pub(super) fn local() -> &'static Location {
    static LOCAL: OnceLock<Location> = OnceLock::new();
    LOCAL.get_or_init(|| {
        #[cfg(unix)]
        {
            unix::load()
        }
        #[cfg(windows)]
        {
            windows::load()
        }
    })
}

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
    let local = chrono::DateTime::from_timestamp(seconds + zone.offset, 0)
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
    if zone.name.bytes().is_empty() {
        // Go truncates seconds toward zero before selecting the numeric sign.
        let minutes = zone.offset / 60;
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
        out.extend_from_slice(zone.name.bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_counts_do_not_allocate_tables_and_names_share_storage() {
        let mut bytes = b"TZif\0".to_vec();
        bytes.resize(20, 0);
        for count in [0_u32, 0, 0, 0, u32::MAX, 1] {
            bytes.extend_from_slice(&count.to_be_bytes());
        }
        assert!(decode(&bytes).is_none());
        bytes.truncate(20);
        for count in [0_u32, 0, 0, 0, 2, 4] {
            bytes.extend_from_slice(&count.to_be_bytes());
        }
        bytes.extend_from_slice(&[0; 12]);
        bytes.extend_from_slice(b"RAW\0");
        let location = decode(&bytes).expect("two valid shared designations");
        assert!(Arc::ptr_eq(
            &location.zones[0].name.bytes,
            &location.zones[1].name.bytes
        ));
        assert_eq!(location.zones[0].name.bytes(), b"RAW");
    }
}
