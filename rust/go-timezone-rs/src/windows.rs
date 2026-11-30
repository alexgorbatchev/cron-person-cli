// Copyright 2009 The Go Authors. All rights reserved.
// Copyright 2015 The Go Authors. All rights reserved.
// BSD-3-Clause; see ../NOTICES.md and ../LICENSE.
// Modified: Rust translation of time/zoneinfo_windows.go. Deliberately use
// GetTimeZoneInformation's current rules for the same 200-year table as Go.
use super::{Location, Transition, Zone};
use chrono::{Datelike, NaiveDate};
use std::ptr;
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, SYSTEMTIME},
        System::{
            Environment::ExpandEnvironmentStringsW,
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_READ,
                REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegLoadMUIStringW,
                RegOpenKeyExW, RegQueryValueExW,
            },
            Time::{GetTimeZoneInformation, TIME_ZONE_ID_INVALID, TIME_ZONE_INFORMATION},
        },
    },
    core::w,
};
#[path = "windows_abbreviations.rs"]
mod abbreviations;

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: this key owns exactly one successfully opened registry handle.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn trim(text: &[u16]) -> &[u16] {
    &text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())]
}
fn open(parent: HKEY, name: &[u16], access: u32) -> Option<Key> {
    let mut key = ptr::null_mut();
    // SAFETY: name is terminated; output points to live handle storage.
    if unsafe { RegOpenKeyExW(parent, name.as_ptr(), 0, access, &mut key) } == 0 {
        Some(Key(key))
    } else {
        None
    }
}

fn system_directory() -> Option<Vec<u16>> {
    let mut buffer = vec![0; 100];
    loop {
        // SAFETY: static terminated input; writable buffer has the advertised length.
        let n = unsafe {
            ExpandEnvironmentStringsW(
                w!("%SystemRoot%\\system32\\"),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        if n == 0 {
            return None;
        }
        if n as usize <= buffer.len() {
            return Some(buffer);
        }
        buffer.resize(n as usize, 0);
    }
}

fn value(key: &Key, name: &str, mui: bool) -> Option<Vec<u16>> {
    let name = wide(name);
    let mut buffer = vec![0_u16; if mui { 1024 } else { 32 }];
    let mut directory: Option<Vec<u16>> = None;
    let mut initial = true;
    loop {
        let mut n = if mui {
            buffer.len() as u32
        } else {
            (buffer.len() * 2) as u32
        };
        let mut ty = 0;
        // SAFETY: key is open; all names are terminated; buffers and output
        // lengths are live. MUI's length unit deliberately follows Go's wrapper.
        let error = unsafe {
            if mui {
                RegLoadMUIStringW(
                    key.0,
                    name.as_ptr(),
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    &mut n,
                    0,
                    directory.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
                )
            } else {
                RegQueryValueExW(
                    key.0,
                    name.as_ptr(),
                    ptr::null(),
                    &mut ty,
                    buffer.as_mut_ptr().cast(),
                    &mut n,
                )
            }
        };
        let first = std::mem::replace(&mut initial, false);
        if mui && first && error == ERROR_FILE_NOT_FOUND {
            directory = Some(system_directory()?);
            continue;
        }
        if error == ERROR_MORE_DATA {
            let size = if mui {
                n as usize
            } else {
                (n as usize).div_ceil(2)
            };
            if size <= buffer.len() {
                return None;
            }
            buffer.resize(size, 0);
            continue;
        }
        if error != 0 || (!mui && ty != REG_SZ && ty != REG_EXPAND_SZ) {
            return None;
        }
        if !mui {
            buffer.truncate((n as usize) / 2);
        }
        return Some(trim(&buffer).to_vec());
    }
}

fn english_name(standard: &[u16], daylight: &[u16]) -> Option<String> {
    let standard = String::from_utf16_lossy(standard);
    let daylight = String::from_utf16_lossy(daylight);
    let zones = open(
        HKEY_LOCAL_MACHINE,
        &wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones"),
        KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE,
    )?;
    let mut index = 0;
    let mut name = vec![0; 256];
    let mut names = Vec::new();
    loop {
        let mut n = name.len() as u32;
        // SAFETY: zones is open; all unused outputs are null; name is writable.
        let error = unsafe {
            RegEnumKeyExW(
                zones.0,
                index,
                name.as_mut_ptr(),
                &mut n,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if error == ERROR_MORE_DATA {
            name.resize(name.len() * 2, 0);
            continue;
        }
        if error == windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS {
            break;
        }
        if error != 0 {
            return None;
        }
        index += 1;
        let mut terminated = name[..n as usize].to_vec();
        terminated.push(0);
        names.push(terminated);
    }
    for name in names {
        let Some(key) = open(zones.0, &name, KEY_READ) else {
            continue;
        };
        // Failure of either MUI query switches both queries to Std/Dlt.
        let pair = value(&key, "MUI_Std", true)
            .and_then(|std| value(&key, "MUI_Dlt", true).map(|dst| (std, dst)))
            .or_else(|| {
                value(&key, "Std", false)
                    .and_then(|std| value(&key, "Dlt", false).map(|dst| (std, dst)))
            });
        if let Some((std, dst)) = pair
            && String::from_utf16_lossy(&std) == standard
            && (String::from_utf16_lossy(&dst) == daylight || standard == daylight)
        {
            return Some(String::from_utf16_lossy(trim(&name)));
        }
    }
    None
}

fn names(info: &TIME_ZONE_INFORMATION) -> (Vec<u8>, Vec<u8>) {
    let std = trim(&info.StandardName);
    let dst = trim(&info.DaylightName);
    let mapped = abbreviations::lookup(&String::from_utf16_lossy(std))
        .or_else(|| english_name(std, dst).and_then(|s| abbreviations::lookup(&s)));
    if let Some((std, dst)) = mapped {
        return (std.as_bytes().to_vec(), dst.as_bytes().to_vec());
    }
    let caps = |s: &[u16]| {
        s.iter()
            .filter(|&&c| (65..=90).contains(&c))
            .map(|&c| c as u8)
            .collect()
    };
    (caps(std), caps(dst))
}

fn pseudo_unix(year: i32, date: &SYSTEMTIME) -> Option<i64> {
    let first = NaiveDate::from_ymd_opt(year, u32::from(date.wMonth), 1)?;
    let day = 1
        + (i64::from(date.wDayOfWeek) - i64::from(first.weekday().num_days_from_sunday()))
            .rem_euclid(7);
    let mut day = day + (i64::from(date.wDay) - 1).min(4) * 7;
    if date.wDay >= 5 {
        let next = if date.wMonth == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1)?
        } else {
            NaiveDate::from_ymd_opt(year, u32::from(date.wMonth) + 1, 1)?
        };
        if day > (next - first).num_days() {
            day -= 7;
        }
    }
    Some(
        first.and_hms_opt(0, 0, 0)?.and_utc().timestamp()
            + (day - 1) * 86400
            + i64::from(date.wHour) * 3600
            + i64::from(date.wMinute) * 60
            + i64::from(date.wSecond),
    )
}

pub(super) fn from_info(info: &TIME_ZONE_INFORMATION, year: i32) -> Option<Location> {
    let (std, dst) = names(info);
    let mut zones = vec![Zone {
        name: std.as_slice().into(),
        offset: -i64::from(info.Bias) * 60,
        dst: false,
    }];
    let mut transitions = Vec::new();
    if info.StandardDate.wMonth == 0 {
        transitions.push(Transition {
            when: i64::MIN,
            index: 0,
        });
    } else {
        // Bias addition happens as signed int32 in the Go source.
        zones[0].offset = -i64::from(info.Bias.wrapping_add(info.StandardBias)) * 60;
        zones.push(Zone {
            name: dst.as_slice().into(),
            offset: -i64::from(info.Bias.wrapping_add(info.DaylightBias)) * 60,
            dst: true,
        });
        let (a, b, ia, ib) = if info.StandardDate.wMonth > info.DaylightDate.wMonth {
            (&info.DaylightDate, &info.StandardDate, 1, 0)
        } else {
            (&info.StandardDate, &info.DaylightDate, 0, 1)
        };
        for y in year - 100..year + 100 {
            transitions.push(Transition {
                when: pseudo_unix(y, a)? - zones[ib].offset,
                index: ia,
            });
            transitions.push(Transition {
                when: pseudo_unix(y, b)? - zones[ia].offset,
                index: ib,
            });
        }
    }
    let mut location = Location {
        zones,
        transitions,
        extension: Vec::new(),
        cache: None,
    };
    location.initialize_cache(super::now());
    Some(location)
}

pub(super) fn load() -> Location {
    let mut info = TIME_ZONE_INFORMATION::default();
    // SAFETY: OS writes the full structure into properly aligned live storage.
    if unsafe { GetTimeZoneInformation(&mut info) } == TIME_ZONE_ID_INVALID {
        return Location::utc();
    }
    let year = chrono::DateTime::from_timestamp(super::now(), 0)
        .expect("current OS time fits calendar")
        .year();
    from_info(&info, year).unwrap_or_else(Location::utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(standard: &str, daylight: &str, bias: i32) -> TIME_ZONE_INFORMATION {
        let mut result = TIME_ZONE_INFORMATION {
            Bias: bias,
            ..Default::default()
        };
        for (out, name) in [
            (&mut result.StandardName, standard),
            (&mut result.DaylightName, daylight),
        ] {
            for (out, unit) in out.iter_mut().zip(name.encode_utf16()) {
                *out = unit;
            }
        }
        result
    }
    fn rendered(location: &Location, time: &str) -> Vec<u8> {
        let utc = chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M:%SZ")
            .expect("fixture UTC time")
            .and_utc()
            .timestamp();
        let zone = location.lookup(utc);
        let date = chrono::DateTime::from_timestamp(utc + zone.offset_seconds(), 0)
            .expect("fixture calendar plus offset");
        let mut rendered = format!(
            "{}{:04}{}",
            if date.year() < 0 { "-" } else { "" },
            date.year().unsigned_abs(),
            date.format("-%m-%d %H:%M:%S ")
        )
        .into_bytes();
        rendered.extend_from_slice(zone.abbreviation());
        rendered
    }

    #[test]
    fn fixed_zones_ignore_standard_bias_and_map_english_abbreviations() {
        let mut tzi = info("India Standard Time", "India Standard Time", -330);
        tzi.StandardBias = 37;
        let zone = from_info(&tzi, 2026).expect("fixed Windows zone");
        assert_eq!(
            rendered(&zone, "1800-01-01T00:00:00Z"),
            b"1800-01-01 05:30:00 IST"
        );
        assert_eq!(
            rendered(&zone, "9999-12-31T23:59:59Z"),
            b"10000-01-01 05:29:59 IST"
        );
    }

    #[test]
    fn northern_current_rules_preserve_edges_and_the_finite_table() {
        let mut tzi = info("Pacific Standard Time", "Pacific Daylight Time", 480);
        tzi.StandardDate = SYSTEMTIME {
            wMonth: 11,
            wDay: 1,
            wHour: 2,
            ..Default::default()
        };
        tzi.DaylightDate = SYSTEMTIME {
            wMonth: 3,
            wDay: 2,
            wHour: 2,
            ..Default::default()
        };
        tzi.DaylightBias = -60;
        let zone = from_info(&tzi, 2026).expect("Pacific Windows zone");
        assert_eq!(zone.transitions.len(), 400);
        for (input, output) in [
            ("2020-03-08T09:59:59Z", "2020-03-08 01:59:59 PST"),
            ("2020-03-08T10:00:00Z", "2020-03-08 03:00:00 PDT"),
            ("2020-11-01T08:59:59Z", "2020-11-01 01:59:59 PDT"),
            ("2020-11-01T09:00:00Z", "2020-11-01 01:00:00 PST"),
            // Windows Go applies this year's rules backwards only inside its
            // generated table; outside it the first/last standard zone wins.
            ("1800-07-01T00:00:00Z", "1800-06-30 16:00:00 PST"),
            ("9999-07-01T00:00:00Z", "9999-06-30 16:00:00 PST"),
        ] {
            assert_eq!(rendered(&zone, input), output.as_bytes());
        }
    }

    #[test]
    fn southern_last_week_transitions_keep_the_previous_offset() {
        let mut tzi = info(
            "AUS Eastern Standard Time",
            "AUS Eastern Daylight Time",
            -600,
        );
        tzi.StandardDate = SYSTEMTIME {
            wMonth: 4,
            wDay: 5,
            wHour: 3,
            ..Default::default()
        };
        tzi.DaylightDate = SYSTEMTIME {
            wMonth: 10,
            wDay: 5,
            wHour: 2,
            ..Default::default()
        };
        tzi.DaylightBias = -60;
        let zone = from_info(&tzi, 2026).expect("southern Windows zone");
        for (input, output) in [
            ("2020-04-25T15:59:59Z", "2020-04-26 02:59:59 AEDT"),
            ("2020-04-25T16:00:00Z", "2020-04-26 02:00:00 AEST"),
            ("2020-10-24T15:59:59Z", "2020-10-25 01:59:59 AEST"),
            ("2020-10-24T16:00:00Z", "2020-10-25 03:00:00 AEDT"),
        ] {
            assert_eq!(rendered(&zone, input), output.as_bytes());
        }
    }
}
