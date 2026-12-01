// Build-info decoding is derived from Go 1.26.11 debug/buildinfo and
// runtime/debug.ParseBuildInfo. Copyright 2021 The Go Authors. BSD-3-Clause;
// see NOTICES.md and LICENSE-GO. Object layout validation uses object.
use object::read::ReadRef;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::ops::{Bound, Range, RangeBounds};

/// Legacy Go settings are byte strings, including escaped non-UTF-8 values.
pub type Settings = HashMap<Vec<u8>, Vec<u8>>;
type BuildSetting = (Vec<u8>, Vec<u8>);

const MAGIC: &[u8] = b"\xff Go buildinf:";
const ABSENT: &str = "not a Go executable";
const FORMAT: &str = "unrecognized file format";

#[derive(Clone, Copy)]
struct Region {
    address: u64,
    offset: u64,
    size: u64,
}

#[derive(Clone, Copy)]
struct Source<'a, R: ReadRef<'a>> {
    data: R,
    base: u64,
    length: u64,
    lifetime: PhantomData<&'a [u8]>,
}

impl<'a, R: ReadRef<'a>> Source<'a, R> {
    fn new(data: R) -> Option<Self> {
        Some(Self {
            data,
            base: 0,
            length: data.len().ok()?,
            lifetime: PhantomData,
        })
    }
    fn len(self) -> usize {
        usize::try_from(self.length).unwrap_or(usize::MAX)
    }
    fn get(self, range: impl RangeBounds<usize>) -> Option<&'a [u8]> {
        let start = match range.start_bound() {
            Bound::Included(n) => *n,
            Bound::Excluded(n) => n.checked_add(1)?,
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(n) => n.checked_add(1)?,
            Bound::Excluded(n) => *n,
            Bound::Unbounded => self.len(),
        };
        if start > end {
            return None;
        }
        self.read_bytes_at(start as u64, (end - start) as u64).ok()
    }
    fn starts_with(self, bytes: &[u8]) -> bool {
        self.get(..bytes.len()) == Some(bytes)
    }
    fn number(self, offset: usize, size: usize, little: bool) -> Option<u64> {
        number(
            self.get(offset..offset.checked_add(size)?)?,
            0,
            size,
            little,
        )
    }
    fn slice(self, offset: u64, length: u64) -> Option<Self> {
        if offset.checked_add(length)? > self.length {
            return None;
        }
        Some(Self {
            base: self.base.checked_add(offset)?,
            length,
            ..self
        })
    }
}

impl<'a, R: ReadRef<'a>> ReadRef<'a> for Source<'a, R> {
    fn len(self) -> Result<u64, ()> {
        Ok(self.length)
    }
    fn read_bytes_at(self, offset: u64, size: u64) -> Result<&'a [u8], ()> {
        if offset.checked_add(size).ok_or(())? > self.length {
            return Err(());
        }
        self.data
            .read_bytes_at(self.base.checked_add(offset).ok_or(())?, size)
    }
    fn read_bytes_at_until(self, range: Range<u64>, delimiter: u8) -> Result<&'a [u8], ()> {
        if range.start > range.end || range.end > self.length {
            return Err(());
        }
        self.data.read_bytes_at_until(
            self.base.checked_add(range.start).ok_or(())?
                ..self.base.checked_add(range.end).ok_or(())?,
            delimiter,
        )
    }
}

struct Image<'a, R: ReadRef<'a>> {
    bytes: Source<'a, R>,
    regions: Vec<Region>,
    start: u64,
    size: u64,
}

fn number(bytes: &[u8], offset: usize, size: usize, little: bool) -> Option<u64> {
    let bytes = bytes.get(offset..offset.checked_add(size)?)?;
    let mut result = 0;
    for index in 0..size {
        let index = if little { size - index - 1 } else { index };
        result = (result << 8) | u64::from(bytes[index]);
    }
    Some(result)
}

fn name(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len())]
}

impl<'a, R: ReadRef<'a>> Image<'a, R> {
    fn parse(bytes: Source<'a, R>) -> Option<Self> {
        if bytes.len() < 16 {
            return None;
        }
        let mut image = Self {
            bytes,
            regions: Vec::new(),
            start: 0,
            size: 0,
        };
        if bytes.starts_with(b"\x7fELF") {
            // The generic parser validates the whole table and string-table structure.
            object::File::parse(bytes).ok()?;
            let is64 = bytes.get(4..5)?[0] == 2;
            let little = bytes.get(5..6)?[0] == 1;
            let n = |at: usize, size: usize| {
                number(bytes.get(at..at.checked_add(size)?)?, 0, size, little)
            };
            let (phoff, shoff, phsize, phnum, shsize, mut shnum, mut strings) = if is64 {
                (
                    n(32, 8)?,
                    n(40, 8)?,
                    n(54, 2)?,
                    n(56, 2)?,
                    n(58, 2)?,
                    n(60, 2)?,
                    n(62, 2)?,
                )
            } else {
                (
                    n(28, 4)?,
                    n(32, 4)?,
                    n(42, 2)?,
                    n(44, 2)?,
                    n(46, 2)?,
                    n(48, 2)?,
                    n(50, 2)?,
                )
            };
            if shoff > 0 && shnum == 0 {
                let at = usize::try_from(shoff).ok()?;
                if n(at + 4, 4)? != 0 {
                    return None;
                }
                shnum = n(at + if is64 { 32 } else { 20 }, if is64 { 8 } else { 4 })?;
                if shnum < 0xff00 {
                    return None;
                }
                if strings == 0xffff {
                    strings = n(at + if is64 { 40 } else { 24 }, 4)?;
                    if strings < 0xff00 {
                        return None;
                    }
                }
            }
            for index in 0..phnum {
                let at = usize::try_from(phoff.checked_add(index.checked_mul(phsize)?)?).ok()?;
                let kind = n(at, 4)?;
                let flags = n(at + if is64 { 4 } else { 24 }, 4)?;
                let offset = n(at + if is64 { 8 } else { 4 }, if is64 { 8 } else { 4 })?;
                let address = n(at + if is64 { 16 } else { 8 }, if is64 { 8 } else { 4 })?;
                let size = n(at + if is64 { 32 } else { 16 }, if is64 { 8 } else { 4 })?;
                let memory = n(at + if is64 { 40 } else { 20 }, if is64 { 8 } else { 4 })?;
                image.regions.push(Region {
                    address,
                    offset,
                    size,
                });
                if image.size == 0 && kind == 1 && flags & 3 == 2 {
                    image.start = address;
                    image.size = memory;
                }
            }
            let string_at =
                usize::try_from(shoff.checked_add(strings.checked_mul(shsize)?)?).ok()?;
            let string_offset = if shnum == 0 {
                0
            } else {
                n(
                    string_at + if is64 { 24 } else { 16 },
                    if is64 { 8 } else { 4 },
                )?
            };
            for index in 0..shnum {
                let at = usize::try_from(shoff.checked_add(index.checked_mul(shsize)?)?).ok()?;
                let string = usize::try_from(string_offset.checked_add(n(at, 4)?)?).ok()?;
                if bytes.get(string..string.checked_add(13)?) == Some(b".go.buildinfo\0") {
                    image.start = n(at + if is64 { 16 } else { 12 }, if is64 { 8 } else { 4 })?;
                    image.size = n(at + if is64 { 32 } else { 20 }, if is64 { 8 } else { 4 })?;
                    break;
                }
            }
        } else if bytes.starts_with(b"MZ") {
            object::File::parse(bytes).ok()?;
            let pe = usize::try_from(bytes.number(60, 4, true)?).ok()?;
            let count = bytes.number(pe + 6, 2, true)?;
            let optional_size = usize::try_from(bytes.number(pe + 20, 2, true)?).ok()?;
            let optional = pe + 24;
            let base = if bytes.number(optional, 2, true)? == 0x20b {
                bytes.number(optional + 24, 8, true)?
            } else {
                bytes.number(optional + 28, 4, true)?
            };
            for index in 0..count {
                let at = optional + optional_size + usize::try_from(index).ok()? * 40;
                let address = bytes.number(at + 12, 4, true)?;
                let size = bytes.number(at + 16, 4, true)?;
                let flags = bytes.number(at + 36, 4, true)?;
                image.regions.push(Region {
                    address: address.checked_add(base)?,
                    offset: bytes.number(at + 20, 4, true)?,
                    size,
                });
                if image.size == 0 && address != 0 && size != 0 && flags & !0x600000 == 0xc0000040 {
                    image.start = address.checked_add(base)?;
                    image.size = bytes.number(at + 8, 4, true)?;
                }
            }
        } else if bytes.starts_with(b"\xca\xfe\xba\xbe") || bytes.starts_with(b"\xca\xfe\xba\xbf") {
            let fat64 = bytes.get(3..4)?[0] == 0xbf;
            if bytes.number(4, 4, false)? == 0 {
                return None;
            }
            let offset = bytes.number(16, if fat64 { 8 } else { 4 }, false)?;
            let size = bytes.number(
                if fat64 { 24 } else { 20 },
                if fat64 { 8 } else { 4 },
                false,
            )?;
            return Self::parse(bytes.slice(offset, size)?);
        } else if matches!(
            bytes.get(..4),
            Some(
                b"\xcf\xfa\xed\xfe"
                    | b"\xce\xfa\xed\xfe"
                    | b"\xfe\xed\xfa\xcf"
                    | b"\xfe\xed\xfa\xce"
            )
        ) {
            object::File::parse(bytes).ok()?;
            let magic = bytes.get(..4)?;
            let little = magic[0] != 0xfe;
            let is64 = magic[0] == 0xcf || magic[3] == 0xcf;
            let mut at = if is64 { 32 } else { 28 };
            for _ in 0..bytes.number(16, 4, little)? {
                let command = bytes.number(at, 4, little)?;
                let size = usize::try_from(bytes.number(at + 4, 4, little)?).ok()?;
                if size < 8 {
                    return None;
                }
                if command == if is64 { 0x19 } else { 1 } {
                    let segment_name = name(bytes.get(at + 8..at + 24)?);
                    let width = if is64 { 8 } else { 4 };
                    let address = bytes.number(at + 24, width, little)?;
                    let memory = bytes.number(at + 24 + width, width, little)?;
                    let offset = bytes.number(at + 24 + 2 * width, width, little)?;
                    let file_size = bytes.number(at + 24 + 3 * width, width, little)?;
                    let max_protection = bytes.number(at + 24 + 4 * width, 4, little)?;
                    let protection = bytes.number(at + 28 + 4 * width, 4, little)?;
                    if segment_name != b"__PAGEZERO" {
                        image.regions.push(Region {
                            address,
                            offset,
                            size: file_size,
                        });
                    }
                    if image.size == 0
                        && segment_name != b"__PAGEZERO"
                        && address != 0
                        && file_size != 0
                        && max_protection == 3
                        && protection == 3
                    {
                        image.start = address;
                        image.size = memory;
                    }
                    let count = bytes.number(at + 32 + 4 * width, 4, little)?;
                    let section_at = at + if is64 { 72 } else { 56 };
                    for index in 0..count {
                        let section =
                            section_at + usize::try_from(index).ok()? * if is64 { 80 } else { 68 };
                        if name(bytes.get(section..section + 16)?) == b"__go_buildinfo" {
                            image.start = bytes.number(section + 32, width, little)?;
                            image.size = bytes.number(section + 32 + width, width, little)?;
                        }
                    }
                }
                at = at.checked_add(size)?;
            }
        } else if matches!(bytes.number(0, 4, false)?, 0x1eb | 0x8a97 | 0x647) {
            let magic = bytes.number(0, 4, false)?;
            let header = if magic == 0x8a97 { 40 } else { 32 };
            let text = bytes.number(4, 4, false)?;
            let data_size = bytes.number(8, 4, false)?;
            image.regions.push(Region {
                address: header + text,
                offset: header + text,
                size: data_size,
            });
            image.start = header + text;
            image.size = data_size;
        } else {
            // object also supports XCOFF; use its canonical sections for Go's data image.
            use object::{Object as _, ObjectSection as _};
            let file = object::File::parse(bytes).ok()?;
            if file.format() != object::BinaryFormat::Xcoff {
                return None;
            }
            for section in file.sections() {
                let Some((offset, size)) = section.file_range() else {
                    continue;
                };
                image.regions.push(Region {
                    address: section.address(),
                    offset,
                    size,
                });
                if image.size == 0
                    && matches!(section.flags(), object::SectionFlags::Xcoff { s_flags } if s_flags.0 & 0xffff == 0x40)
                {
                    image.start = section.address();
                    image.size = size;
                }
            }
        }
        Some(image)
    }

    fn read(&self, address: u64, size: u64) -> Result<&'a [u8], &'static str> {
        for region in &self.regions {
            if address >= region.address && address - region.address < region.size {
                let delta = address - region.address;
                let offset = region.offset.checked_add(delta).ok_or(FORMAT)?;
                let length = size.min(region.size - delta);
                let start = usize::try_from(offset).map_err(|_| FORMAT)?;
                let end = usize::try_from(offset.checked_add(length).ok_or(FORMAT)?)
                    .map_err(|_| FORMAT)?;
                if start > self.bytes.len() {
                    return Err(ABSENT);
                }
                return self
                    .bytes
                    .get(start..end.min(self.bytes.len()))
                    .ok_or(ABSENT);
            }
        }
        Err(FORMAT)
    }

    fn string(&self, address: u64) -> Result<(&'a [u8], u64), &'static str> {
        let prefix = self.read(address, 10)?;
        let (mut length, mut count) = (0_u64, 0_u64);
        for (index, byte) in prefix.iter().enumerate() {
            if index == 9 && *byte > 1 {
                return Err(ABSENT);
            }
            length |= u64::from(byte & 127) << (index * 7);
            if byte & 128 == 0 {
                count = index as u64 + 1;
                break;
            }
        }
        if count == 0 {
            return Err(ABSENT);
        }
        let start = address.checked_add(count).ok_or(ABSENT)?;
        let bytes = self.read(start, length)?;
        if bytes.len() as u64 != length {
            return Err(ABSENT);
        }
        Ok((bytes, start.checked_add(length).ok_or(ABSENT)?))
    }

    fn pointer_string(&self, address: u64, width: usize, little: bool) -> Option<&'a [u8]> {
        let header = self.read(address, 2 * width as u64).ok()?;
        let start = number(header, 0, width, little)?;
        let length = number(header, width, width, little)?;
        let data = self.read(start, length).ok()?;
        (data.len() as u64 == length).then_some(data)
    }
}

/// Read legacy Go build settings. Absence is distinct from a malformed object.
pub fn settings(bytes: &[u8]) -> Result<Settings, String> {
    settings_source(Source::new(bytes).ok_or(FORMAT)?)
}

/// Read only requested object tables and Go data ranges; large legacy Go files
/// retain ReaderAt semantics without allocating the entire executable.
pub fn settings_reader(reader: impl std::io::Read + std::io::Seek) -> Result<Settings, String> {
    let cache = object::read::ReadCache::new(reader);
    settings_source(Source::new(&cache).ok_or(FORMAT)?)
}

fn settings_source<'a, R: ReadRef<'a>>(bytes: Source<'a, R>) -> Result<Settings, String> {
    let image = Image::parse(bytes).ok_or(FORMAT)?;
    if image.size == 0 {
        return Err(ABSENT.into());
    }
    let end = image.start.checked_add(image.size).ok_or(FORMAT)?;
    let mut at = image.start.checked_add(15).ok_or(FORMAT)? & !15;
    let mut found = None;
    while at < end {
        let chunk = image.read(at, (end - at).min(1 << 20))?;
        for offset in (0..chunk.len()).step_by(16) {
            if chunk.get(offset..offset + MAGIC.len()) == Some(MAGIC) {
                found = Some(at + offset as u64);
                break;
            }
        }
        if found.is_some() {
            break;
        }
        at = at.checked_add((end - at).min(1 << 20)).ok_or(FORMAT)?;
    }
    let address = found.ok_or(ABSENT)?;
    let header = image.read(address, 32)?;
    if header.len() < 32 {
        return Err(ABSENT.into());
    }
    let (version, module) = if header[15] & 2 != 0 {
        let (version, next) = image.string(address + 32)?;
        let (module, _) = image.string(next)?;
        (version, module)
    } else {
        let width = usize::from(header[14]);
        if width != 4 && width != 8 {
            return Err(ABSENT.into());
        }
        let little = header[15] & 1 == 0;
        let version = number(header, 16, width, little)
            .and_then(|address| image.pointer_string(address, width, little))
            .unwrap_or_default();
        let module = number(header, 16 + width, width, little)
            .and_then(|address| image.pointer_string(address, width, little))
            .unwrap_or_default();
        (version, module)
    };
    if version.is_empty() {
        return Err(ABSENT.into());
    }
    let module = if module.len() >= 33 && module[module.len() - 17] == b'\n' {
        &module[16..module.len() - 16]
    } else {
        b""
    };
    parse_module_bytes(module)
}

fn quoted_prefix(text: &[u8]) -> Option<(usize, Vec<u8>)> {
    let quote = *text.first()?;
    if quote == b'`' {
        let end = text[1..].iter().position(|byte| *byte == b'`')? + 1;
        return Some((
            end + 1,
            text[1..end]
                .iter()
                .copied()
                .filter(|byte| *byte != b'\r')
                .collect(),
        ));
    }
    if quote != b'"' {
        return None;
    }
    let (mut value, mut at) = (Vec::new(), 1);
    while at < text.len() {
        let byte = text[at];
        at += 1;
        if byte == b'"' {
            return Some((at, value));
        }
        if byte == b'\n' {
            return None;
        }
        if byte != b'\\' {
            if byte < 0x80 {
                value.push(byte);
            } else {
                let tail = &text[at - 1..];
                let valid = match std::str::from_utf8(tail) {
                    Ok(text) => Some(text),
                    Err(error) if error.valid_up_to() > 0 => {
                        std::str::from_utf8(&tail[..error.valid_up_to()]).ok()
                    }
                    Err(_) => None,
                };
                if let Some(ch) = valid.and_then(|text| text.chars().next()) {
                    value.extend_from_slice(&tail[..ch.len_utf8()]);
                    at += ch.len_utf8() - 1;
                } else {
                    value.extend_from_slice("\u{fffd}".as_bytes());
                }
            }
            continue;
        }
        let escape = *text.get(at)?;
        at += 1;
        let simple = match escape {
            b'a' => Some(7),
            b'b' => Some(8),
            b'f' => Some(12),
            b'n' => Some(10),
            b'r' => Some(13),
            b't' => Some(9),
            b'v' => Some(11),
            b'\\' => Some(b'\\'),
            b'"' => Some(b'"'),
            _ => None,
        };
        if let Some(byte) = simple {
            value.push(byte);
            continue;
        }
        let (radix, count, first) = match escape {
            b'x' => (16, 2, 0),
            b'u' => (16, 4, 0),
            b'U' => (16, 8, 0),
            b'0'..=b'7' => (8, 2, u32::from(escape - b'0')),
            _ => return None,
        };
        let mut code = first;
        for _ in 0..count {
            code = code
                .checked_mul(radix)?
                .checked_add(char::from(*text.get(at)?).to_digit(radix)?)?;
            at += 1;
        }
        if radix == 8 || escape == b'x' {
            value.push(u8::try_from(code).ok()?);
        } else {
            value.extend_from_slice(char::from_u32(code)?.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    None
}

/// Parse every module/build line, including malformed unrelated module entries.
pub fn parse_module(data: &str) -> Result<Settings, String> {
    parse_module_bytes(data.as_bytes())
}

pub fn parse_module_bytes(data: &[u8]) -> Result<Settings, String> {
    let mut settings = HashMap::new();
    let mut last = false;
    for (index, line) in data.split_inclusive(|byte| *byte == b'\n').enumerate() {
        if !line.ends_with(b"\n") {
            break;
        }
        let line = &line[..line.len() - 1];
        let parse = || -> Result<Option<BuildSetting>, String> {
            if let Some(module) = line
                .strip_prefix(b"mod\t")
                .or_else(|| line.strip_prefix(b"dep\t"))
            {
                let columns = module.split(|byte| *byte == b'\t').count();
                if columns != 2 && columns != 3 {
                    return Err(format!("expected 2 or 3 columns; got {columns}"));
                }
            } else if let Some(module) = line.strip_prefix(b"=>\t") {
                let columns = module.split(|byte| *byte == b'\t').count();
                if columns != 3 {
                    return Err(format!("expected 3 columns for replacement; got {columns}"));
                }
                if !last {
                    return Err("replacement with no module on previous line".into());
                }
            } else if let Some(kv) = line.strip_prefix(b"build\t") {
                if kv.is_empty() {
                    return Err("build line missing '='".into());
                }
                if kv.starts_with(b"=") {
                    return Err("build line with missing key".into());
                }
                let (key, raw) = if matches!(kv[0], b'`' | b'"') {
                    let (prefix, key) =
                        quoted_prefix(kv).ok_or("invalid quoted key in build line")?;
                    let tail = &kv[prefix..];
                    if tail.is_empty() {
                        return Err("build line missing '=' after quoted key".into());
                    }
                    if !tail.starts_with(b"=") {
                        return Err(format!(
                            "unexpected character after quoted key: {}",
                            quote_byte(tail[0])
                        ));
                    }
                    (key, &tail[1..])
                } else {
                    let equal = kv
                        .iter()
                        .position(|byte| *byte == b'=')
                        .ok_or("build line missing '=' after key")?;
                    let (key, raw) = (&kv[..equal], &kv[equal + 1..]);
                    if key.iter().any(|byte| b"= \t\r\n\"`".contains(byte)) {
                        return Err(format!(
                            "unquoted key {} must be quoted",
                            crate::compat::quote(key)
                        ));
                    }
                    (key.to_vec(), raw)
                };
                let value = if matches!(raw.first(), Some(b'`' | b'"')) {
                    let (prefix, value) =
                        quoted_prefix(raw).ok_or("invalid quoted value in build line")?;
                    if prefix != raw.len() {
                        return Err("invalid quoted value in build line".into());
                    }
                    value
                } else {
                    if raw.iter().any(|byte| b" \t\r\n\"`".contains(byte)) {
                        return Err(format!(
                            "unquoted value {} must be quoted",
                            crate::compat::quote(raw)
                        ));
                    }
                    raw.to_vec()
                };
                return Ok(Some((key, value)));
            }
            Ok(None)
        };
        match parse().map_err(|error| {
            format!("could not parse Go build info: line {}: {error}", index + 1)
        })? {
            Some((key, value)) => {
                settings.insert(key, value);
            }
            None if line.starts_with(b"mod\t") || line.starts_with(b"dep\t") => last = true,
            None if line.starts_with(b"=>\t") => last = false,
            None => {}
        }
    }
    Ok(settings)
}

fn quote_byte(byte: u8) -> String {
    match byte {
        b'\'' => "'\\\''".into(),
        b'"' => "'\"'".into(),
        _ => {
            let mut encoded = [0; 4];
            let quoted =
                crate::compat::quote(char::from(byte).encode_utf8(&mut encoded).as_bytes());
            format!("'{}'", &quoted[1..quoted.len() - 1])
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/buildinfo.rs"]
mod boundary_tests;
