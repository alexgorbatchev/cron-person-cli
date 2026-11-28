//! Serde JSON adapters for Go's encoding and diagnostic conventions.
use unicode_general_category::{GeneralCategory, get_general_category};

fn printable(ch: char) -> bool {
    ch == ' '
        || !matches!(
            get_general_category(ch),
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::Unassigned
                | GeneralCategory::PrivateUse
                | GeneralCategory::Surrogate
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
                | GeneralCategory::SpaceSeparator
        )
}

pub fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

pub fn quote(text: &str, delimiter: char) -> String {
    let mut out = delimiter.to_string();
    for ch in text.chars() {
        match ch {
            ch if ch == delimiter || ch == '\\' => {
                out.extend(['\\', ch]);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\0'..='\u{1f}' | '\u{7f}' => out.push_str(&format!("\\x{:02x}", ch as u32)),
            ch if !printable(ch) && ch <= '\u{ffff}' => {
                out.push_str(&format!("\\u{:04x}", ch as u32))
            }
            ch if !printable(ch) => out.push_str(&format!("\\U{:08x}", ch as u32)),
            _ => out.push(ch),
        }
    }
    out.push(delimiter);
    out
}

// Go replaces every invalid UTF-8 byte and every unpaired UTF-16 escape with U+FFFD.
// Offsets retain the original bytes for syntax diagnostics after replacement expansion.
pub fn text(bytes: &[u8]) -> (String, Vec<usize>) {
    let mut out = Vec::new();
    let mut offsets = Vec::new();
    let mut at = 0;
    for chunk in bytes.utf8_chunks() {
        out.extend_from_slice(chunk.valid().as_bytes());
        offsets.extend(at..at + chunk.valid().len());
        at += chunk.valid().len();
        for _ in chunk.invalid() {
            out.extend([0xef, 0xbf, 0xbd]);
            offsets.extend([at; 3]);
            at += 1;
        }
    }
    let mut i = 0;
    let mut string = false;
    while i < out.len() {
        if out[i] == b'"' {
            string = !string;
        } else if string && out[i] == b'\\' {
            if let Some(unit) = hex_unit(&out, i) {
                if (0xd800..=0xdbff).contains(&unit)
                    && hex_unit(&out, i + 6).is_some_and(|next| (0xdc00..=0xdfff).contains(&next))
                {
                    i += 12;
                    continue;
                }
                if (0xd800..=0xdfff).contains(&unit) {
                    out[i + 2..i + 6].copy_from_slice(b"fffd");
                }
                i += 6;
                continue;
            }
            i += 1;
        }
        i += 1;
    }
    // INFALLIBLE: all original valid UTF-8 is copied; replacement and escape edits are valid UTF-8.
    (String::from_utf8(out).expect("validated UTF-8"), offsets)
}

fn hex_unit(bytes: &[u8], index: usize) -> Option<u16> {
    let digits = bytes.get(index..)?.strip_prefix(br"\u")?.get(..4)?;
    u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

/// Render Go decoder diagnostics using the caller's target type for scalar errors.
/// `offsets` comes from `text`; `go_type` names the original Go destination type.
pub fn syntax(
    error: &serde_json::Error,
    text: &str,
    original: &[u8],
    offsets: &[usize],
    go_type: &str,
) -> String {
    let start = text
        .split_inclusive('\n')
        .take(error.line().saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    let mut index = (start + error.column()).saturating_sub(1);
    // All structural bytes are ASCII; split by bytes because columns can point
    // inside UTF-8 replacement sequences from the original input.
    if let Err(error) = structure(&text.as_bytes()[..(index + 1).min(text.len())]) {
        return error;
    }
    if error.is_eof() {
        return if original.iter().all(|byte| space(*byte)) {
            "EOF"
        } else {
            "unexpected EOF"
        }
        .into();
    }
    let message = error.to_string();
    // SliceRead reports an unconsumed control at its preceding byte, whereas
    // malformed escapes report after all four hex positions have been consumed.
    if message.starts_with("control character") {
        index += 1;
    } else if message.starts_with("invalid escape") {
        let start = index.saturating_sub(5);
        if let Some(escape) = text.as_bytes()[start..index.min(text.len())]
            .windows(2)
            .rposition(|bytes| bytes == br"\u")
        {
            let digits = start + escape + 2;
            if let Some(bad) = text.as_bytes()[digits..(digits + 4).min(text.len())]
                .iter()
                .position(|byte| !byte.is_ascii_hexdigit())
            {
                index = digits + bad;
            }
        }
    }
    let byte = original
        .get(offsets.get(index).copied().unwrap_or(original.len()))
        .copied()
        .unwrap_or(0);
    let before = &text.as_bytes()[..index.min(text.len())];
    let literal = if message.starts_with("expected ident") {
        ["true", "false", "null"].iter().find_map(|literal| {
            (1..literal.len())
                .rev()
                .find(|&size| before.ends_with(&literal.as_bytes()[..size]))
                .map(|size| {
                    format!(
                        "in literal {literal} (expecting '{}')",
                        literal.as_bytes()[size] as char
                    )
                })
        })
    } else {
        None
    };
    let context = match message.split(" at line ").next().unwrap_or("") {
        "key must be a string" | "expected `\"`" => "looking for beginning of object key string",
        "expected `:`" => "after object key",
        "expected `,` or `}`" => "after object key:value pair",
        "expected `,` or `]`" => "after array element",
        "trailing comma" if byte == b'}' => "looking for beginning of object key string",
        "invalid escape" if before.iter().rev().take(5).any(|byte| *byte == b'u') => {
            "in \\u hexadecimal character escape"
        }
        "invalid escape" => "in string escape code",
        "invalid number" => {
            if index + 1 == text.len()
                && (before.ends_with(b".")
                    || matches!(
                        text.as_bytes().last(),
                        Some(b'.' | b'+' | b'-' | b'e' | b'E')
                    ))
            {
                return "unexpected EOF".into();
            }
            if before.ends_with(b"0") && byte.is_ascii_digit() {
                match structure(before).unwrap_or_default() {
                    None => {
                        return format!(
                            "json: cannot unmarshal number into Go value of type {go_type}"
                        );
                    }
                    Some(b'[') => "after array element",
                    _ => "after object key:value pair",
                }
            } else if before.ends_with(b".") {
                "after decimal point in numeric literal"
            } else if ["e", "E", "e+", "E+", "e-", "E-"]
                .iter()
                .any(|end| before.ends_with(end.as_bytes()))
            {
                "in exponent of numeric literal"
            } else {
                "in numeric literal"
            }
        }
        message if message.starts_with("control character") => "in string literal",
        _ => "looking for beginning of value",
    };
    let quoted = quote(&(byte as char).to_string(), '\'');
    format!(
        "invalid character {quoted} {}",
        literal.as_deref().unwrap_or(context)
    )
}

// RawValue validates iteratively without a nesting limit. Recover the diagnostic
// container context and match Go's 10,000-level scanner limit over a validated value
// or the prefix reached before its first syntax error. Serde owns all grammar checks.
pub fn structure(prefix: &[u8]) -> Result<Option<u8>, String> {
    let mut stack = Vec::new();
    let mut string = false;
    let mut escaped = false;
    for &byte in prefix {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if string => escaped = true,
            b'"' => string = !string,
            b'[' | b'{' if !string && stack.len() >= 10_000 => {
                return Err(format!(
                    "invalid character '{}' exceeded max depth",
                    byte as char
                ));
            }
            b'[' | b'{' if !string => stack.push(byte),
            b']' | b'}' if !string => {
                stack.pop();
            }
            _ => (),
        }
    }
    Ok(stack.last().copied())
}
