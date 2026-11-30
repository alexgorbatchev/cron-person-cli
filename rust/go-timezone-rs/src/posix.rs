// Copyright 2009 The Go Authors. All rights reserved.
// BSD-3-Clause; see ../NOTICES.md and ../LICENSE.
// Modified: UTC-only Rust translation of time/zoneinfo.go tzset and rule helpers.
use super::Zone;
use chrono::{Datelike, NaiveDate};

struct Parser<'a>(&'a [u8]);
impl<'a> Parser<'a> {
    fn name(&mut self) -> Option<&'a [u8]> {
        if self.0.first() == Some(&b'<') {
            let end = self.0.iter().position(|&b| b == b'>')?;
            let name = &self.0[1..end];
            self.0 = &self.0[end + 1..];
            Some(name)
        } else {
            let end = self
                .0
                .iter()
                .position(|b| b.is_ascii_digit() || matches!(b, b',' | b'-' | b'+'))
                .unwrap_or(self.0.len());
            if end < 3 {
                return None;
            }
            let name = &self.0[..end];
            self.0 = &self.0[end..];
            Some(name)
        }
    }
    fn number(&mut self, min: i32, max: i32) -> Option<i32> {
        let mut n = 0;
        let len = self.0.iter().take_while(|b| b.is_ascii_digit()).count();
        if len == 0 {
            return None;
        }
        for b in &self.0[..len] {
            n = n * 10 + i32::from(b - b'0');
            if n > max {
                return None;
            }
        }
        if n < min {
            return None;
        }
        self.0 = &self.0[len..];
        Some(n)
    }
    fn eat(&mut self, byte: u8) -> bool {
        if self.0.first() != Some(&byte) {
            return false;
        }
        self.0 = &self.0[1..];
        true
    }
    fn offset(&mut self) -> Option<i32> {
        let negative = if self.eat(b'+') {
            false
        } else {
            self.eat(b'-')
        };
        let mut n = self.number(0, 168)? * 3600;
        if self.eat(b':') {
            n += self.number(0, 59)? * 60;
            if self.eat(b':') {
                n += self.number(0, 59)?;
            }
        }
        Some(if negative { -n } else { n })
    }
    fn rule(&mut self) -> Option<Rule> {
        let kind = if self.eat(b'J') {
            Kind::Julian(self.number(1, 365)?)
        } else if self.eat(b'M') {
            let month = self.number(1, 12)?;
            if !self.eat(b'.') {
                return None;
            }
            let week = self.number(1, 5)?;
            if !self.eat(b'.') {
                return None;
            }
            Kind::Month(month, week, self.number(0, 6)?)
        } else {
            Kind::Day(self.number(0, 365)?)
        };
        let time = if self.eat(b'/') { self.offset()? } else { 7200 };
        Some(Rule { kind, time })
    }
}
enum Kind {
    Julian(i32),
    Day(i32),
    Month(i32, i32, i32),
}
struct Rule {
    kind: Kind,
    time: i32,
}
impl Rule {
    fn seconds(&self, year: i32, offset: i64) -> Option<i64> {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let day = match self.kind {
            Kind::Julian(day) => day - 1 + i32::from(leap && day >= 60),
            Kind::Day(day) => day,
            Kind::Month(month, week, weekday) => {
                // Keep Go's truncating Zeller arithmetic at year zero too.
                let m = (month + 9) % 12 + 1;
                let y = year - i32::from(month <= 2);
                let dow = ((26 * m - 2) / 10 + 1 + y % 100 + (y % 100) / 4 + (y / 100) / 4
                    - 2 * (y / 100))
                    .rem_euclid(7);
                let mut day = (weekday - dow).rem_euclid(7);
                let first = NaiveDate::from_ymd_opt(year, month as u32, 1)?;
                let next = if month == 12 {
                    NaiveDate::from_ymd_opt(year + 1, 1, 1)?
                } else {
                    NaiveDate::from_ymd_opt(year, month as u32 + 1, 1)?
                };
                let days = (next - first).num_days() as i32;
                for _ in 1..week {
                    if day + 7 >= days {
                        break;
                    }
                    day += 7;
                }
                first.ordinal0() as i32 + day
            }
        };
        Some(i64::from(day) * 86400 + i64::from(self.time) - offset)
    }
}

pub(super) fn lookup(bytes: &[u8], last: i64, seconds: i64) -> Option<(Zone, i64, i64)> {
    let mut p = Parser(bytes);
    let mut standard = Zone {
        name: p.name()?.into(),
        offset: -i64::from(p.offset()?),
        dst: false,
    };
    if p.0.is_empty() || p.0[0] == b',' {
        return Some((standard, last, i64::MAX));
    }
    let mut daylight = Zone {
        name: p.name()?.into(),
        offset: 0,
        dst: true,
    };
    daylight.offset = if p.0.is_empty() || p.0[0] == b',' {
        standard.offset + 3600
    } else {
        -i64::from(p.offset()?)
    };
    if p.0.is_empty() {
        p.0 = b",M3.2.0,M11.1.0";
    }
    if !p.eat(b',') && !p.eat(b';') {
        return None;
    }
    let start = p.rule()?;
    if !p.eat(b',') {
        return None;
    }
    let end = p.rule()?;
    if !p.0.is_empty() {
        return None;
    }
    let date = chrono::DateTime::from_timestamp(seconds, 0)?;
    let year = date.year();
    // Go intentionally uses truncating remainder, including before the epoch.
    let ysec = i64::from(date.ordinal0()) * 86400 + seconds % 86400;
    let ystart = seconds - ysec;
    let mut start = start.seconds(year, standard.offset)?;
    let mut end = end.seconds(year, daylight.offset)?;
    if end < start {
        std::mem::swap(&mut start, &mut end);
        std::mem::swap(&mut standard, &mut daylight);
    }
    Some(if ysec < start {
        (standard, ystart, start + ystart)
    } else if ysec >= end {
        (standard, end + ystart, ystart + 365 * 86400)
    } else {
        (daylight, start + ystart, end + ystart)
    })
}
