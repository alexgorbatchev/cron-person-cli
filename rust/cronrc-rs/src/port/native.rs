//! Native byte-preserving cronrc stream parser.
use super::{raw, schedule};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

const DESCRIPTORS: [&str; 8] = [
    "@reboot",
    "@yearly",
    "@annually",
    "@monthly",
    "@weekly",
    "@daily",
    "@midnight",
    "@hourly",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub line_number: usize,
    pub schedule: Vec<u8>,
    pub command: Vec<u8>,
    pub raw: Vec<u8>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronFile {
    pub path: PathBuf,
    pub dir: PathBuf,
    pub hash: String,
    pub env: BTreeMap<String, Vec<u8>>,
    pub tasks: Vec<Task>,
}

/// Quote arbitrary bytes with Go's `%q` string escaping, including invalid UTF-8.
pub fn quote(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    let mut rest = bytes;
    while let Some(&b) = rest.first() {
        if b >= 128 {
            let n = match b {
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => 0,
            };
            if n > 0
                && let Some(text) = rest.get(..n).and_then(|s| std::str::from_utf8(s).ok())
            {
                use unicode_general_category::{GeneralCategory as C, get_general_category};
                let c = text.chars().next().unwrap_or('\u{fffd}');
                if matches!(
                    get_general_category(c),
                    C::Control
                        | C::Format
                        | C::Surrogate
                        | C::PrivateUse
                        | C::Unassigned
                        | C::SpaceSeparator
                        | C::LineSeparator
                        | C::ParagraphSeparator
                ) {
                    if u32::from(c) <= 0xffff {
                        out.push_str(&format!("\\u{:04x}", u32::from(c)));
                    } else {
                        out.push_str(&format!("\\U{:08x}", u32::from(c)));
                    }
                } else {
                    out.push(c);
                }
                rest = &rest[n..];
                continue;
            }
        }
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            7 => out.push_str("\\a"),
            8 => out.push_str("\\b"),
            11 => out.push_str("\\v"),
            12 => out.push_str("\\f"),
            0x20..=0x7e => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
        rest = &rest[1..];
    }
    out.push('"');
    out
}

fn trim(bytes: &[u8]) -> &[u8] {
    // Decode edge codepoints only, retaining invalid UTF-8 inside Go byte strings.
    let mut bytes = bytes;
    loop {
        let n = match bytes.first() {
            Some(0..=127) => 1,
            Some(0xc2..=0xdf) => 2,
            Some(0xe0..=0xef) => 3,
            Some(0xf0..=0xf4) => 4,
            _ => break,
        };
        if bytes
            .get(..n)
            .and_then(|s| std::str::from_utf8(s).ok())
            .is_some_and(|s| s.chars().all(char::is_whitespace))
        {
            bytes = &bytes[n..];
        } else {
            break;
        }
    }
    while let Some(last) = bytes.last() {
        let n = if *last < 128 {
            1
        } else {
            (2..=4)
                .find(|n| {
                    *n <= bytes.len() && std::str::from_utf8(&bytes[bytes.len() - n..]).is_ok()
                })
                .unwrap_or(0)
        };
        if n > 0
            && std::str::from_utf8(&bytes[bytes.len() - n..])
                .is_ok_and(|s| s.chars().all(char::is_whitespace))
        {
            bytes = &bytes[..bytes.len() - n];
        } else {
            break;
        }
    }
    bytes
}

fn assignment(line: &[u8]) -> Option<(&str, &[u8])> {
    let equal = line.iter().position(|b| *b == b'=')?;
    let key = line[..equal].trim_ascii_end();
    if key.is_empty()
        || !(key[0].is_ascii_alphabetic() || key[0] == b'_')
        || !key.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return None;
    }
    if !line[key.len()..equal]
        .iter()
        .all(|b| matches!(b, b' ' | b'\t'))
    {
        return None;
    }
    let key = std::str::from_utf8(key).ok()?;
    let mut value = trim(&line[equal + 1..]);
    if value.len() >= 2 && matches!(value[0], b'\'' | b'"') && value.first() == value.last() {
        value = &value[1..value.len() - 1];
    }
    Some((key, value))
}

fn split(line: &[u8], count: usize) -> Option<(Vec<&[u8]>, &[u8])> {
    let space = |b: u8| matches!(b, b'\t'..=b'\r' | b' ' | 0x85 | 0xa0);
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < count {
        while i < line.len() && space(line[i]) {
            i += 1;
        }
        let start = i;
        while i < line.len() && !space(line[i]) {
            i += 1;
        }
        if i == start {
            return None;
        }
        fields.push(&line[start..i]);
    }
    let command = trim(&line[i..]);
    (!command.is_empty()).then_some((fields, command))
}

fn task(line: &[u8], number: usize, raw: &[u8]) -> Result<Task, String> {
    let descriptor = line.starts_with(b"@");
    let (fields, command) = split(line, if descriptor { 1 } else { 5 }).ok_or_else(|| {
        if descriptor {
            "invalid descriptor line: expected schedule and command".to_owned()
        } else {
            "invalid crontab line format: expected at least 5 schedule fields and a command"
                .to_owned()
        }
    })?;
    let schedule = fields.join(&b' ');
    if descriptor {
        if schedule == b"@every" {
            return Err("unsupported @every interval schedule: system crontab only supports 5-field schedules or @reboot, @yearly, @annually, @monthly, @weekly, @daily, @midnight, @hourly".to_owned());
        }
        if !DESCRIPTORS.iter().any(|d| d.as_bytes() == schedule) {
            return Err(format!(
                "invalid schedule descriptor {}: supported descriptors are @reboot, @yearly, @annually, @monthly, @weekly, @daily, @midnight, @hourly",
                quote(&schedule)
            ));
        }
    } else {
        schedule::fields(&String::from_utf8_lossy(&schedule))
            .map_err(|e| format!("invalid cron schedule {}: {e}", quote(&schedule)))?;
    }
    if command.contains(&0) || command.contains(&b'\r') {
        return Err(
            "command contains a carriage return or NUL, which a crontab entry cannot hold"
                .to_owned(),
        );
    }
    Ok(Task {
        line_number: number,
        schedule,
        command: command.to_vec(),
        raw: raw.to_vec(),
    })
}

/// Parse a byte stream, retaining scanner normalization separately from raw-file identity.
pub fn parse(reader: impl Read, path: &Path) -> Result<CronFile, String> {
    let path = raw::absolute(path).unwrap_or_else(|_| path.to_owned());
    let dir = path.parent().unwrap_or(Path::new(".")).to_owned();
    let mut file = CronFile {
        path,
        dir,
        hash: String::new(),
        env: BTreeMap::new(),
        tasks: Vec::new(),
    };
    let mut reader = BufReader::new(reader);
    let mut lines = Vec::new();
    let mut number = 0;
    loop {
        let mut line = Vec::new();
        let read = reader.by_ref().take(65536).read_until(b'\n', &mut line);
        let (n, scan_error) = match read {
            Ok(n) => (n, None),
            Err(e) => (line.len(), Some(e)),
        };
        if n == 0 {
            if let Some(error) = scan_error {
                return Err(format!("scanning cronrc: {error}"));
            }
            break;
        }
        if n == 65536 && line.last() != Some(&b'\n') {
            return Err("scanning cronrc: bufio.Scanner: token too long".to_owned());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        number += 1;
        let trimmed = trim(&line);
        if !trimmed.is_empty() && !trimmed.starts_with(b"#") {
            if let Some((key, value)) = assignment(trimmed) {
                file.env.insert(key.to_owned(), value.to_vec());
            } else {
                file.tasks
                    .push(task(trimmed, number, &line).map_err(|e| format!("line {number}: {e}"))?);
            }
        }
        lines.push(line);
        if let Some(error) = scan_error {
            return Err(format!("scanning cronrc: {error}"));
        }
    }
    file.hash = raw::compute_hash(&lines.join(&b'\n'));
    Ok(file)
}

#[derive(Debug)]
pub enum ParseFileError {
    Read { path: PathBuf, source: raw::Error },
    Parse(String),
}
impl ParseFileError {
    pub fn error_bytes(&self) -> Vec<u8> {
        match self {
            Self::Read { path, source } => [
                b"reading cronrc file ".as_slice(),
                &raw::path_bytes(path),
                b": ",
                &source.error_bytes(),
            ]
            .concat(),
            Self::Parse(message) => message.as_bytes().to_vec(),
        }
    }
    pub fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Read {
                source: raw::Error::Io { source, .. },
                ..
            } => source.raw_os_error(),
            _ => None,
        }
    }
}
impl std::fmt::Display for ParseFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.error_bytes()))
    }
}
impl std::error::Error for ParseFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse(_) => None,
        }
    }
}

/// Parse an actual file, retaining original path bytes in I/O diagnostics.
pub fn parse_file(path: &Path) -> Result<CronFile, ParseFileError> {
    let data = raw::read_file(path).map_err(|source| ParseFileError::Read {
        path: path.to_owned(),
        source,
    })?;
    let mut file = parse(data.as_slice(), path).map_err(ParseFileError::Parse)?;
    file.hash = raw::compute_hash(&data);
    Ok(file)
}
