//! System-crontab grammar derived from robfig/cron v3.0.1 parser.go (MIT).
//! Application normalization follows internal/cronrc; see ../../THIRD-PARTY-NOTICES.md.
use super::{english, native::quote};

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

pub fn normalize_dow(field: &str) -> String {
    field
        .split(',')
        .map(|part| {
            let (base, step) = part
                .split_once('/')
                .map_or((part, None), |(b, s)| (b, Some(s)));
            if base == "7" && step.is_none() {
                return "0".to_owned();
            }
            if let Some((low, "7")) = base.split_once('-')
                && low.len() == 1
                && (b'0'..=b'7').contains(&low.as_bytes()[0])
            {
                return match (low, step) {
                    ("7", None) => "0".to_owned(),
                    ("7", Some(s)) => format!("0-0/{s}"),
                    (_, None) => format!("{low}-6,0"),
                    (_, Some(s)) => format!("{low}-6/{s}"),
                };
            }
            part.to_owned()
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn integer(expr: &str) -> Result<u64, String> {
    // Go's released targets use 64-bit int. Atoi rejects whitespace, Unicode digits and sign-only strings.
    let digits = expr.strip_prefix(['+', '-']).unwrap_or(expr);
    let parsed = (|| {
        if digits.is_empty() {
            return Err("invalid syntax");
        }
        let mut number = 0_u64;
        for digit in digits.bytes() {
            if !digit.is_ascii_digit() {
                return Err("invalid syntax");
            }
            number = number
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(digit - b'0')))
                .ok_or("value out of range")?;
        }
        let limit = i64::MAX as u64 + u64::from(expr.starts_with('-'));
        if number > limit {
            return Err("value out of range");
        }
        Ok(number)
    })();
    let number = parsed.map_err(|reason| {
        format!(
            "failed to parse int from {expr}: strconv.Atoi: parsing {}: {reason}",
            quote(expr.as_bytes())
        )
    })?;
    if expr.starts_with('-') && number != 0 {
        return Err(format!("negative number (-{number}) not allowed: {expr}"));
    }
    Ok(number)
}

fn named(expr: &str, index: usize) -> Result<u64, String> {
    let names: &[&str] = match index {
        3 => &MONTHS,
        4 => &DAYS,
        _ => &[],
    };
    if let Some(n) = names.iter().position(|s| expr.to_lowercase() == *s) {
        return Ok(n as u64 + u64::from(index == 3));
    }
    integer(expr)
}

fn range(expr: &str, index: usize, min: u64, max: u64) -> Result<u64, String> {
    let parts: Vec<_> = expr.split('/').collect();
    let bounds: Vec<_> = parts[0].split('-').collect();
    let (start, mut end) = if matches!(bounds[0], "*" | "?") {
        (min, max)
    } else {
        let start = named(bounds[0], index)?;
        let end = match bounds.len() {
            1 => start,
            2 => named(bounds[1], index)?,
            _ => return Err(format!("too many hyphens: {expr}")),
        };
        (start, end)
    };
    let step = match parts.len() {
        1 => 1,
        2 => {
            let step = integer(parts[1])?;
            if bounds.len() == 1 {
                end = max;
            }
            step
        }
        _ => return Err(format!("too many slashes: {expr}")),
    };
    if start < min {
        return Err(format!(
            "beginning of range ({start}) below minimum ({min}): {expr}"
        ));
    }
    if end > max {
        return Err(format!(
            "end of range ({end}) above maximum ({max}): {expr}"
        ));
    }
    if start > end {
        return Err(format!(
            "beginning of range ({start}) beyond end of range ({end}): {expr}"
        ));
    }
    if step == 0 {
        return Err(format!("step of range should be a positive number: {expr}"));
    }
    // Bounds are at most 59; filtering avoids increment overflow on huge valid steps.
    Ok((start..=end)
        .filter(|n| (n - start) % step == 0)
        .fold(0, |bits, n| bits | (1 << n)))
}

pub fn fields(schedule: &str) -> Result<([String; 5], [Vec<u16>; 5]), String> {
    let mut fields: [String; 5] = schedule
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| {
            format!(
                "expected exactly 5 fields, found {}: [{}]",
                schedule.split_whitespace().count(),
                schedule.split_whitespace().collect::<Vec<_>>().join(" ")
            )
        })?;
    fields[4] = normalize_dow(&fields[4]);
    let mut values: [Vec<u16>; 5] = Default::default();
    for (i, field) in fields.iter().enumerate() {
        let min = u64::from(i == 2 || i == 3);
        let max = [59, 23, 31, 12, 6][i];
        let mut bits = 0;
        // FieldsFunc drops empty comma components, including the all-empty case.
        for expr in field.split(',').filter(|s| !s.is_empty()) {
            bits |= range(expr, i, min, max)?;
        }
        values[i] = (0..60).filter(|v| bits & (1 << v) != 0).collect();
    }
    Ok((fields, values))
}

// Portable Go fast cases stay exact. Other names use the approved Jiff database
// semantics rather than reproducing Go's custom TZif/ZIP loader and diagnostics.
fn timezone_prefix_error(schedule: &str) -> Option<String> {
    let first = schedule.split_whitespace().next()?;
    let name = first
        .strip_prefix("TZ=")
        .or_else(|| first.strip_prefix("CRON_TZ="))?;
    let location = if matches!(name, "" | "UTC" | "Local") {
        Ok(())
    } else if name.contains("..") || name.starts_with(['/', '\\']) {
        Err("time: invalid location name".to_owned())
    } else {
        let database = match std::env::var_os("ZONEINFO").filter(|path| !path.is_empty()) {
            Some(path) => jiff::tz::TimeZoneDatabase::from_dir(path),
            None => Ok(jiff::tz::TimeZoneDatabase::bundled()),
        };
        database
            .and_then(|db| db.get(name))
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    let error = if let Err(error) = location {
        format!("provided bad location {name}: {error}")
    } else {
        let mut tokens: Vec<_> = schedule.split_whitespace().map(str::to_owned).collect();
        tokens[4] = normalize_dow(&tokens[4]);
        format!(
            "expected exactly 5 fields, found 4: [{}]",
            tokens[1..].join(" ")
        )
    };
    Some(format!("parsing schedule for description: {error}"))
}

pub fn describe(schedule: &str) -> Result<String, String> {
    if schedule == "@reboot" {
        return Ok("At system startup".to_owned());
    }
    let expanded = match schedule {
        "@yearly" | "@annually" => "0 0 1 1 *",
        "@monthly" => "0 0 1 * *",
        "@weekly" => "0 0 * * 0",
        "@daily" | "@midnight" => "0 0 * * *",
        "@hourly" => "0 * * * *",
        _ => schedule,
    };
    if expanded.split_whitespace().count() != 5 {
        return Err(format!(
            "expected a five-field schedule or supported alias, got {}",
            quote(expanded.as_bytes())
        ));
    }
    if let Some(error) = timezone_prefix_error(expanded) {
        return Err(error);
    }
    let (mut fields, values) =
        fields(expanded).map_err(|e| format!("parsing schedule for description: {e}"))?;
    let day_or = !fields[2].contains(['*', '?']) && !fields[4].contains(['*', '?']);
    let periods = [60, 24, 31, 12, 7];
    for i in 0..5 {
        let field = &fields[i];
        if field == "*"
            || field == "?"
            || field
                .strip_prefix("*/")
                .and_then(|s| integer(s).ok())
                .is_some_and(|n| n > 0 && n < periods[i] && (i > 1 || periods[i] % n == 0))
        {
            continue;
        }
        fields[i] = values[i]
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
    }
    if day_or {
        let dow = std::mem::replace(&mut fields[4], "*".to_owned());
        let first = english::describe(&fields)?;
        fields[2] = "*".to_owned();
        fields[4] = dow;
        return Ok(format!("{first}; or {}", english::describe(&fields)?));
    }
    english::describe(&fields)
}
