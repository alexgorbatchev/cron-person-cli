// Copyright 2009 The Go Authors. All rights reserved.
// BSD-3-Clause; see ../NOTICES.md and ../LICENSE.
// Modified: narrow Rust translation of Go 1.26.11 time/zoneinfo*.go for
// UTC-instant lookup only. Preserve permissive decoding and raw designations.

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

/// Decoded timezone rules, queried only from UTC instants toward local offsets.
pub struct Location {
    zones: Vec<Zone>,
    transitions: Vec<Transition>,
    extension: Vec<u8>,
    cache: Option<(Zone, i64, i64)>,
}

/// The reviewed upstream version; source hashes are pinned by the qualification manifest.
pub const REFERENCE_GO_VERSION: &str = "go1.26.11";
/// The Go reference's linked root captured at this crate's compilation.
pub const COMPILED_GOROOT: &str = env!("GO_TIMEZONE_COMPILED_GOROOT");

/// Offset and raw designation for one UTC instant. Labels are never UTF-8-normalized.
pub struct OffsetInfo {
    offset: i64,
    name: Name,
}
impl OffsetInfo {
    /// Seconds east of UTC; preserves signed-i32 TZif offsets and Windows biases.
    pub fn offset_seconds(&self) -> i64 {
        self.offset
    }
    /// Raw designation bytes, possibly empty or invalid UTF-8.
    pub fn abbreviation(&self) -> &[u8] {
        self.name.bytes()
    }
}
impl Location {
    /// Decode Go's permissive TZif subset. Counts and byte ranges are checked
    /// before allocation; malformed input returns None. No civil-time API.
    pub fn from_tzif(bytes: &[u8]) -> Option<Self> {
        decode(bytes)
    }

    /// Query a UTC Unix-second instant without changing the location. Returned
    /// labels share decoded storage; they do not copy a designation-table suffix.
    pub fn lookup(&self, seconds: i64) -> OffsetInfo {
        let zone = self.lookup_zone(seconds);
        OffsetInfo {
            offset: zone.offset,
            name: zone.name,
        }
    }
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

    fn lookup_zone(&self, seconds: i64) -> Zone {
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
struct Data<'a>(&'a [u8]);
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

fn decode(bytes: &[u8]) -> Option<Location> {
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

/// The process Local location, initialized on first use and retained as in Go.
/// Unix uses raw TZ plus the linked/runtime GOROOT; Windows uses current OS rules.
pub fn local() -> &'static Location {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn instant(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    #[test]
    fn posix_rules_observe_exact_transition_seconds_and_hemispheres() {
        let start = instant(2024, 3, 10, 7);
        let end = instant(2024, 11, 3, 6);
        for rule in [b"EST5EDT".as_slice(), b"EST5EDT4,M3.2.0/2,M11.1.0/2"] {
            for (time, name, offset, dst) in [
                (start - 1, b"EST".as_slice(), -18000, false),
                (start, b"EDT", -14400, true),
                (end - 1, b"EDT", -14400, true),
                (end, b"EST", -18000, false),
            ] {
                let (zone, lower, upper) = posix::lookup(rule, 0, time).unwrap();
                assert_eq!(
                    (zone.name.bytes(), zone.offset, zone.dst),
                    (name, offset, dst)
                );
                assert!(lower <= time && time < upper);
            }
        }
        for (month, name, offset) in [(1, b"AEDT".as_slice(), 39600), (7, b"AEST", 36000)] {
            let (zone, lower, upper) = posix::lookup(
                b"AEST-10AEDT-11,M10.1.0,M4.1.0/3",
                0,
                instant(2024, month, 15, 0),
            )
            .unwrap();
            assert_eq!((zone.name.bytes(), zone.offset), (name, offset));
            assert!(lower < upper);
        }
    }

    #[test]
    fn posix_julian_day_last_week_and_extended_offsets_are_distinct() {
        let leap_day = instant(2024, 2, 29, 0);
        // J60 skips leap day, whereas day 59 counts it.
        assert!(
            !posix::lookup(b"STD0DST,J60/0,J300/0", 0, leap_day)
                .unwrap()
                .0
                .dst
        );
        assert!(
            posix::lookup(b"STD0DST,59/0,300/0", 0, leap_day)
                .unwrap()
                .0
                .dst
        );
        let last_sunday = instant(2024, 3, 31, 0);
        assert!(
            !posix::lookup(b"STD0DST,M3.5.0/0,M10.5.0/0", 0, last_sunday - 1)
                .unwrap()
                .0
                .dst
        );
        assert!(
            posix::lookup(b"STD0DST,M3.5.0/0,M10.5.0/0", 0, last_sunday)
                .unwrap()
                .0
                .dst
        );
        let (zone, lower, upper) = posix::lookup(b"<+054530>-5:45:30", -123, 0).unwrap();
        assert_eq!(zone.name.bytes(), b"+054530");
        assert_eq!((zone.offset, lower, upper), (20730, -123, i64::MAX));
        assert_eq!(posix::lookup(b"STD+1:02:03", 0, 0).unwrap().0.offset, -3723);
        assert!(posix::lookup(b"STD0DST1;J60/-2,J300/+3:30", 0, leap_day).is_some());
    }

    #[test]
    fn malformed_posix_rules_fail_without_accepting_a_valid_prefix() {
        for rule in [
            "",
            "AB0",
            "<missing0",
            "STD",
            "STD169",
            "STD1:60",
            "STD1:2:60",
            "STD0XY",
            "STD0DST0!",
            "STD0DST,M0.1.0,M11.1.0",
            "STD0DST,M3-2.0,M11.1.0",
            "STD0DST,M3.0.0,M11.1.0",
            "STD0DST,M3.2-0,M11.1.0",
            "STD0DST,M3.2.7,M11.1.0",
            "STD0DST,J0,J300",
            "STD0DST,366,300",
            "STD0DST,60;300",
            "STD0DST,60,300trailing",
            "STD0DST,M3.2.0/,M11.1.0",
        ] {
            assert!(posix::lookup(rule.as_bytes(), 0, 0).is_none(), "{rule}");
        }
        assert!(posix::lookup(b"STD0DST", 0, i64::MAX).is_none());
    }

    #[test]
    fn prehistory_selection_and_cache_use_the_same_transition_intervals() {
        let zone = |name: &'static [u8], offset, dst| Zone {
            name: name.into(),
            offset,
            dst,
        };
        let mut location = Location {
            zones: vec![
                zone(b"unused", 1, false),
                zone(b"standard", 2, false),
                zone(b"summer", 3, true),
            ],
            transitions: vec![
                Transition {
                    when: 100,
                    index: 2,
                },
                Transition {
                    when: 200,
                    index: 1,
                },
            ],
            extension: Vec::new(),
            cache: None,
        };
        // A never-used type zero wins before the first transition.
        assert_eq!(location.lookup(99).abbreviation(), b"unused");
        location.transitions.push(Transition {
            when: 300,
            index: 0,
        });
        assert_eq!(location.lookup(99).abbreviation(), b"standard");
        location.initialize_cache(150);
        for (time, expected) in [(99, 2), (100, 3), (199, 3), (200, 2), (299, 2), (300, 1)] {
            assert_eq!(location.lookup(time).offset_seconds(), expected);
        }
        location.zones.iter_mut().for_each(|zone| zone.dst = true);
        assert_eq!(location.first(), 0);
        assert_eq!(Location::utc().lookup(i64::MIN).abbreviation(), b"UTC");
    }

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
        let info = location.lookup(0);
        assert_eq!(info.offset_seconds(), 0);
        assert!(Arc::ptr_eq(&info.name.bytes, &location.zones[0].name.bytes));
        drop(location);
        assert_eq!(info.abbreviation(), b"RAW");
    }
}
