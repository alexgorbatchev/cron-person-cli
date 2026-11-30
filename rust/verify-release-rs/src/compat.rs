//! Small formatting contracts shared by the original Go verifier's boundaries.
use std::fmt::Write as _;
use std::path::Path;
use unicode_general_category::{GeneralCategory, get_general_category};

fn printable(ch: char) -> bool {
    ch == ' '
        || matches!(
            get_general_category(ch),
            GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::TitlecaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
                | GeneralCategory::DecimalNumber
                | GeneralCategory::LetterNumber
                | GeneralCategory::OtherNumber
                | GeneralCategory::ConnectorPunctuation
                | GeneralCategory::DashPunctuation
                | GeneralCategory::OpenPunctuation
                | GeneralCategory::ClosePunctuation
                | GeneralCategory::InitialPunctuation
                | GeneralCategory::FinalPunctuation
                | GeneralCategory::OtherPunctuation
                | GeneralCategory::MathSymbol
                | GeneralCategory::CurrencySymbol
                | GeneralCategory::ModifierSymbol
                | GeneralCategory::OtherSymbol
        )
}

pub fn quote(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    let mut remaining = bytes;
    while !remaining.is_empty() {
        let (ch, size) = match std::str::from_utf8(remaining) {
            Ok(text) => (text.chars().next(), None),
            Err(error) if error.valid_up_to() > 0 => (
                std::str::from_utf8(&remaining[..error.valid_up_to()])
                    .ok()
                    .and_then(|text| text.chars().next()),
                None,
            ),
            Err(_) => (None, Some(1)),
        };
        if let Some(ch) = ch {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\x07' => out.push_str("\\a"),
                '\x08' => out.push_str("\\b"),
                '\x0c' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\x0b' => out.push_str("\\v"),
                ch if !printable(ch) => {
                    if (ch as u32) < 0x20 || ch == '\u{7f}' {
                        let _ = write!(out, "\\x{:02x}", ch as u32);
                    } else if (ch as u32) <= 0xffff {
                        let _ = write!(out, "\\u{:04x}", ch as u32);
                    } else {
                        let _ = write!(out, "\\U{:08x}", ch as u32);
                    }
                }
                ch => out.push(ch),
            }
            remaining = &remaining[ch.len_utf8()..];
        } else {
            let _ = write!(out, "\\x{:02x}", remaining[0]);
            remaining = &remaining[size.unwrap_or(1)..];
        }
    }
    out.push('"');
    out
}

pub fn space(ch: char) -> bool {
    matches!(ch, '\t'..='\r' | ' ' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

/// Go strings can contain invalid UTF-8; trim only valid whitespace runes.
pub fn trim_space(mut bytes: &[u8]) -> &[u8] {
    loop {
        let first = (1..=4.min(bytes.len())).find_map(|size| {
            std::str::from_utf8(&bytes[..size])
                .ok()
                .and_then(|text| text.chars().next().map(|ch| (ch, size)))
        });
        match first {
            Some((ch, size)) if space(ch) => bytes = &bytes[size..],
            _ => break,
        }
    }
    loop {
        let last = (1..=4.min(bytes.len())).find_map(|size| {
            std::str::from_utf8(&bytes[bytes.len() - size..])
                .ok()
                .and_then(|text| text.chars().next().map(|ch| (ch, size)))
        });
        match last {
            Some((ch, size)) if space(ch) => bytes = &bytes[..bytes.len() - size],
            _ => break,
        }
    }
    bytes
}

pub fn injected_version(flags: &str) -> String {
    String::from_utf8_lossy(injected_version_bytes(flags.as_bytes())).into_owned()
}

pub fn injected_version_bytes(flags: &[u8]) -> &[u8] {
    let mut fields = Vec::new();
    let (mut at, mut start) = (0, 0);
    while at < flags.len() {
        let rune = (1..=4.min(flags.len() - at)).find_map(|size| {
            std::str::from_utf8(&flags[at..at + size])
                .ok()
                .and_then(|text| text.chars().next().map(|ch| (ch, size)))
        });
        if let Some((ch, size)) = rune {
            if space(ch) {
                if start < at {
                    fields.push(&flags[start..at]);
                }
                at += size;
                start = at;
                continue;
            }
            at += size;
        } else {
            at += 1;
        }
    }
    if start < at {
        fields.push(&flags[start..at]);
    }
    let mut version = b"".as_slice();
    for (index, field) in fields.iter().enumerate() {
        let assignment = if *field == b"-X" {
            fields.get(index + 1).copied()
        } else {
            field.strip_prefix(b"-X=")
        };
        if let Some(value) = assignment.and_then(|value| value.strip_prefix(b"main.version=")) {
            version = value;
        }
    }
    version
}

/// Byte-valued diagnostics keep Unix paths, argv and legacy Go strings intact.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Diagnostic(Vec<u8>);

impl Diagnostic {
    pub fn parts<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> Self {
        Self(parts.into_iter().flatten().copied().collect())
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn context(self, prefix: impl AsRef<[u8]>) -> Self {
        Self::parts([prefix.as_ref(), self.as_bytes()])
    }
    pub fn contains(&self, text: &str) -> bool {
        text.is_empty()
            || self
                .0
                .windows(text.len())
                .any(|part| part == text.as_bytes())
    }
}
impl From<String> for Diagnostic {
    fn from(value: String) -> Self {
        Self(value.into_bytes())
    }
}
impl From<&str> for Diagnostic {
    fn from(value: &str) -> Self {
        Self(value.as_bytes().to_vec())
    }
}
impl From<Vec<u8>> for Diagnostic {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}
impl AsRef<[u8]> for Diagnostic {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}
impl PartialEq<str> for Diagnostic {
    fn eq(&self, value: &str) -> bool {
        self.0 == value.as_bytes()
    }
}
impl PartialEq<&str> for Diagnostic {
    fn eq(&self, value: &&str) -> bool {
        self == *value
    }
}
impl PartialEq<String> for Diagnostic {
    fn eq(&self, value: &String) -> bool {
        self == value.as_str()
    }
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Formatting is for Rust errors/debugging; CLI I/O writes as_bytes().
        formatter.write_str(&String::from_utf8_lossy(&self.0))
    }
}
impl std::error::Error for Diagnostic {}

pub fn os_bytes(value: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        value.as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        // Pinned Rust Windows OsStr and Go syscall.UTF16ToString retain WTF-8.
        value.as_encoded_bytes().to_vec()
    }
    #[cfg(not(any(unix, windows)))]
    {
        value.to_string_lossy().as_bytes().to_vec()
    }
}
pub fn os_string(value: &[u8]) -> std::ffi::OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(value.to_vec())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut wide = Vec::new();
        let mut rest = value;
        while !rest.is_empty() {
            let valid = match std::str::from_utf8(rest) {
                Ok(text) => {
                    wide.extend(text.encode_utf16());
                    break;
                }
                Err(error) => error.valid_up_to(),
            };
            // This prefix is the one std::str::from_utf8 has just validated.
            wide.extend(std::str::from_utf8(&rest[..valid]).unwrap().encode_utf16());
            rest = &rest[valid..];
            if rest.len() >= 3
                && rest[0] == 0xed
                && (0xa0..=0xbf).contains(&rest[1])
                && (0x80..=0xbf).contains(&rest[2])
            {
                wide.push(
                    (u16::from(rest[0] & 0x0f) << 12)
                        | (u16::from(rest[1] & 0x3f) << 6)
                        | u16::from(rest[2] & 0x3f),
                );
                rest = &rest[3..];
            } else {
                // Go consumes one byte for every malformed UTF-8 rune.
                wide.push(0xfffd);
                rest = &rest[1..];
            }
        }
        std::ffi::OsString::from_wide(&wide)
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::from_utf8_lossy(value).into_owned().into()
    }
}

pub fn io_text(error: &std::io::Error) -> Diagnostic {
    if let Some(failure) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<crate::transport::Failure>())
    {
        return failure.diagnostic();
    }
    if let Some(diagnostic) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Diagnostic>())
    {
        return diagnostic.clone();
    }
    #[cfg(windows)]
    if let Some(code) = error.raw_os_error() {
        return windows_error(code as u32).into();
    }
    if error.kind() == std::io::ErrorKind::UnexpectedEof {
        return "unexpected EOF".into();
    }
    let text = error.to_string();
    text.rsplit_once(" (os error ")
        .map_or(text.clone(), |(message, _)| message.to_ascii_lowercase())
        .into()
}

#[cfg(windows)]
fn windows_error(code: u32) -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        FORMAT_MESSAGE_ARGUMENT_ARRAY, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
        FormatMessageW,
    };
    // Go's syscall.Errno uses US English first, preserves case and removes CR/LF.
    let mut buffer = [0u16; 300];
    for language in [0x409, 0] {
        // SAFETY: the output buffer is writable; IGNORE_INSERTS allows null arguments.
        let count = unsafe {
            FormatMessageW(
                FORMAT_MESSAGE_FROM_SYSTEM
                    | FORMAT_MESSAGE_ARGUMENT_ARRAY
                    | FORMAT_MESSAGE_IGNORE_INSERTS,
                std::ptr::null(),
                code,
                language,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                std::ptr::null(),
            )
        };
        if count != 0 {
            return String::from_utf16_lossy(&buffer[..count as usize])
                .trim_end_matches(['\r', '\n'])
                .to_owned();
        }
    }
    format!("winapi error #{code}")
}

pub fn path_error(operation: &str, path: &Path, error: &std::io::Error) -> Diagnostic {
    Diagnostic::parts([
        operation.as_bytes(),
        b" ",
        &os_bytes(path.as_os_str()),
        b": ",
        io_text(error).as_bytes(),
    ])
}

pub fn joined(errors: Vec<Diagnostic>) -> Result<(), Diagnostic> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Diagnostic::from(
            errors
                .into_iter()
                .map(|error| error.0)
                .collect::<Vec<_>>()
                .join(&b'\n'),
        ))
    }
}
