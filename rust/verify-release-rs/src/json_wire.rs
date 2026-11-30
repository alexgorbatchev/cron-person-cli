//! Go 1.26 encoding/json scanner boundaries (BSD-3-Clause; LICENSE-GO).
//!
//! serde_json validates/decodes normalized string tokens. Go's byte acceptance,
//! first-value framing and syntax diagnostics cannot be delegated to its UTF-8
//! parser. This adapter retains raw timestamp tokens and ordered object members.
use crate::{api_json::Node, compat, compat::Diagnostic};
use std::io::{BufRead, BufReader, Read};

fn invalid(byte: u8, context: &str) -> Diagnostic {
    let quoted = match byte {
        b'\'' => "'\\''".into(),
        b'"' => "'\"'".into(),
        _ => {
            // Go's scanner converts the byte to a rune before string quoting.
            let mut utf8 = [0; 4];
            let q = compat::quote(char::from(byte).encode_utf8(&mut utf8).as_bytes());
            format!("'{}'", &q[1..q.len() - 1])
        }
    };
    format!("invalid character {quoted} {context}").into()
}

struct Input<R> {
    reader: BufReader<R>,
    seen: bool,
}
impl<R: Read> Input<R> {
    fn peek(&mut self) -> Result<Option<u8>, Diagnostic> {
        self.reader
            .fill_buf()
            .map(|b| b.first().copied())
            .map_err(|e| compat::io_text(&e))
    }
    fn take(&mut self) -> Result<u8, Diagnostic> {
        let byte = self.peek()?.ok_or("unexpected EOF")?;
        self.reader.consume(1);
        self.seen = true;
        Ok(byte)
    }
    fn space(&mut self) -> Result<Option<u8>, Diagnostic> {
        loop {
            match self.peek()? {
                Some(b' ' | b'\n' | b'\r' | b'\t') => {
                    self.reader.consume(1);
                }
                other => return Ok(other),
            }
        }
    }
    fn string(&mut self) -> Result<(String, Vec<u8>), Diagnostic> {
        let mut raw = Vec::new();
        loop {
            let byte = self.take()?;
            if byte == b'"' {
                break;
            }
            if byte < 0x20 {
                return Err(invalid(byte, "in string literal"));
            }
            raw.push(byte);
            if byte == b'\\' {
                let escape = self.take()?;
                raw.push(escape);
                match escape {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => (),
                    b'u' => {
                        for _ in 0..4 {
                            let digit = self.take()?;
                            if !digit.is_ascii_hexdigit() {
                                return Err(invalid(digit, "in \\u hexadecimal character escape"));
                            }
                            raw.push(digit);
                        }
                    }
                    other => return Err(invalid(other, "in string escape code")),
                }
            }
        }
        Ok((decode_string(&raw)?, raw))
    }
    fn literal(&mut self, literal: &[u8]) -> Result<(), Diagnostic> {
        for &expected in &literal[1..] {
            let byte = self.take()?;
            if byte != expected {
                let name = std::str::from_utf8(literal).unwrap_or("JSON literal");
                return Err(invalid(
                    byte,
                    &format!("in literal {name} (expecting '{}')", char::from(expected)),
                ));
            }
        }
        Ok(())
    }
    fn digits(&mut self, output: &mut Vec<u8>) -> Result<(), Diagnostic> {
        while self.peek()?.is_some_and(|b| b.is_ascii_digit()) {
            output.push(self.take()?);
        }
        Ok(())
    }
    fn required_digit(&mut self, output: &mut Vec<u8>, context: &str) -> Result<(), Diagnostic> {
        let byte = self.take()?;
        if !byte.is_ascii_digit() {
            return Err(invalid(byte, context));
        }
        output.push(byte);
        self.digits(output)
    }
    fn number(&mut self, first: u8) -> Result<Node, Diagnostic> {
        let mut raw = vec![first];
        let leading = if first == b'-' {
            let byte = self.take()?;
            if !byte.is_ascii_digit() {
                return Err(invalid(byte, "in numeric literal"));
            }
            raw.push(byte);
            byte
        } else {
            first
        };
        if leading != b'0' {
            self.digits(&mut raw)?;
        }
        if self.peek()? == Some(b'.') {
            raw.push(self.take()?);
            self.required_digit(&mut raw, "after decimal point in numeric literal")?;
        }
        if matches!(self.peek()?, Some(b'e' | b'E')) {
            raw.push(self.take()?);
            if matches!(self.peek()?, Some(b'+' | b'-')) {
                raw.push(self.take()?);
            }
            self.required_digit(&mut raw, "in exponent of numeric literal")?;
        }
        // Every byte above is ASCII, and its original spelling is significant.
        Ok(Node::Number(
            String::from_utf8(raw).map_err(|e| e.to_string())?,
        ))
    }
}

fn hex(bytes: &[u8]) -> Option<u16> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| u16::from_str_radix(s, 16).ok())
}

fn decode_string(raw: &[u8]) -> Result<String, Diagnostic> {
    let mut normalized = vec![b'"'];
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'\\' {
            if raw.get(at + 1) == Some(&b'u') {
                let rune = hex(&raw[at + 2..at + 6]).ok_or("invalid JSON unicode escape")?;
                if (0xd800..=0xdfff).contains(&rune) {
                    let low = raw
                        .get(at + 6..at + 12)
                        .filter(|s| s.starts_with(b"\\u"))
                        .and_then(|s| hex(&s[2..]));
                    if rune <= 0xdbff && low.is_some_and(|n| (0xdc00..=0xdfff).contains(&n)) {
                        normalized.extend_from_slice(&raw[at..at + 12]);
                        at += 12;
                    } else {
                        normalized.extend_from_slice(b"\\ufffd");
                        at += 6;
                    }
                    continue;
                }
                normalized.extend_from_slice(&raw[at..at + 6]);
                at += 6;
            } else {
                normalized.extend_from_slice(&raw[at..at + 2]);
                at += 2;
            }
        } else if raw[at].is_ascii() {
            normalized.push(raw[at]);
            at += 1;
        } else {
            let size = (2..=4.min(raw.len() - at))
                .find(|&n| std::str::from_utf8(&raw[at..at + n]).is_ok());
            if let Some(size) = size {
                normalized.extend_from_slice(&raw[at..at + size]);
                at += size;
            } else {
                // utf8.DecodeRune consumes one byte per malformed rune in Go.
                normalized.extend_from_slice("\u{fffd}".as_bytes());
                at += 1;
            }
        }
    }
    normalized.push(b'"');
    serde_json::from_slice(&normalized).map_err(|error| error.to_string().into())
}

enum Frame {
    Array(Vec<Node>),
    Object(Vec<(String, Node)>, Option<String>),
}
struct Frames(Vec<Frame>);
impl std::ops::Deref for Frames {
    type Target = Vec<Frame>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Frames {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for Frames {
    fn drop(&mut self) {
        for frame in self.0.drain(..) {
            match frame {
                Frame::Array(values) => {
                    for value in values {
                        value.discard();
                    }
                }
                Frame::Object(fields, _) => {
                    for (_, value) in fields {
                        value.discard();
                    }
                }
            }
        }
    }
}
enum State {
    Value,
    ArrayFirst,
    Key(bool),
    Colon,
    After,
}

pub(crate) fn decode(reader: impl Read) -> Result<Node, Diagnostic> {
    let mut input = Input {
        reader: BufReader::new(reader),
        seen: false,
    };
    let mut stack = Frames(Vec::new());
    let mut state = State::Value;
    loop {
        let byte = input
            .space()?
            .ok_or_else(|| Diagnostic::from(if input.seen { "unexpected EOF" } else { "EOF" }))?;
        let mut completed = None;
        match state {
            State::Key(first) => {
                if first && byte == b'}' {
                    input.take()?;
                    if let Some(Frame::Object(fields, _)) = stack.pop() {
                        completed = Some(Node::Object(fields));
                    }
                } else {
                    if byte != b'"' {
                        return Err(invalid(byte, "looking for beginning of object key string"));
                    }
                    input.take()?;
                    let (name, _) = input.string()?;
                    if let Some(Frame::Object(_, key)) = stack.last_mut() {
                        *key = Some(name);
                    }
                    state = State::Colon;
                    continue;
                }
            }
            State::Colon => {
                if byte != b':' {
                    return Err(invalid(byte, "after object key"));
                }
                input.take()?;
                state = State::Value;
                continue;
            }
            State::After => match stack.last() {
                Some(Frame::Array(_)) => match byte {
                    b',' => {
                        input.take()?;
                        state = State::Value;
                        continue;
                    }
                    b']' => {
                        input.take()?;
                        if let Some(Frame::Array(v)) = stack.pop() {
                            completed = Some(Node::Array(v));
                        }
                    }
                    _ => return Err(invalid(byte, "after array element")),
                },
                Some(Frame::Object(..)) => match byte {
                    b',' => {
                        input.take()?;
                        state = State::Key(false);
                        continue;
                    }
                    b'}' => {
                        input.take()?;
                        if let Some(Frame::Object(v, _)) = stack.pop() {
                            completed = Some(Node::Object(v));
                        }
                    }
                    _ => return Err(invalid(byte, "after object key:value pair")),
                },
                None => unreachable!("completed roots return below"),
            },
            State::ArrayFirst if byte == b']' => {
                input.take()?;
                if let Some(Frame::Array(v)) = stack.pop() {
                    completed = Some(Node::Array(v));
                }
            }
            State::Value | State::ArrayFirst => {
                input.take()?;
                completed = match byte {
                    b'{' | b'[' => {
                        if stack.len() == 10_000 {
                            return Err(invalid(byte, "exceeded max depth"));
                        }
                        if byte == b'{' {
                            stack.push(Frame::Object(Vec::new(), None));
                            state = State::Key(true);
                        } else {
                            stack.push(Frame::Array(Vec::new()));
                            state = State::ArrayFirst;
                        }
                        continue;
                    }
                    b'"' => {
                        let (s, raw) = input.string()?;
                        Some(Node::String(s, raw))
                    }
                    b't' => {
                        input.literal(b"true")?;
                        Some(Node::Bool)
                    }
                    b'f' => {
                        input.literal(b"false")?;
                        Some(Node::Bool)
                    }
                    b'n' => {
                        input.literal(b"null")?;
                        Some(Node::Null)
                    }
                    b'-' | b'0'..=b'9' => Some(input.number(byte)?),
                    _ => return Err(invalid(byte, "looking for beginning of value")),
                };
            }
        }
        if let Some(value) = completed {
            match stack.last_mut() {
                Some(Frame::Array(values)) => values.push(value),
                Some(Frame::Object(fields, key)) => {
                    fields.push((key.take().ok_or("missing JSON object key")?, value))
                }
                None => {
                    // A scalar needs one lookahead byte (or clean EOF). Unlike
                    // arrays/objects, a transport failure here wins over decode.
                    if !matches!(value, Node::Array(_) | Node::Object(_)) {
                        input.peek()?;
                    }
                    return Ok(value);
                }
            }
            state = State::After;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_is_confined_to_string_tokens() {
        for bytes in [b"\xff".as_slice(), b"[\xff]"] {
            assert!(
                decode(bytes)
                    .unwrap_err()
                    .as_bytes()
                    .starts_with("invalid character 'ÿ'".as_bytes())
            );
        }
        let Node::String(value, raw) =
            decode(b"\"\xff\xe2\x82\\ud800\\udc00\\udc00\"".as_slice()).unwrap()
        else {
            panic!("string expected")
        };
        assert_eq!(value, "\u{fffd}\u{fffd}\u{fffd}\u{10000}\u{fffd}");
        assert_eq!(raw, b"\xff\xe2\x82\\ud800\\udc00\\udc00");
        assert!(matches!(
            decode(b"{}\xff".as_slice()).unwrap(),
            Node::Object(_)
        ));
    }
    #[test]
    fn invalid_bytes_use_go_character_quoting_without_utf8_replacement() {
        for (byte, quoted) in [
            (0, "'\\x00'"),
            (b'\n', "'\\n'"),
            (b'\'', "'\\''"),
            (b'"', "'\"'"),
            (b'\\', "'\\\\'"),
            (0x7f, "'\\x7f'"),
            (0x80, "'\\u0080'"),
            (0xa0, "'\\u00a0'"),
            (0xad, "'\\u00ad'"),
            (0xe9, "'é'"),
            (0xff, "'ÿ'"),
        ] {
            assert_eq!(
                invalid(byte, "looking for beginning of value"),
                format!("invalid character {quoted} looking for beginning of value"),
            );
        }
    }
    #[test]
    fn syntax_failure_precedes_schema_projection_and_keeps_go_context() {
        for (bytes, message) in [
            (
                b"{x:1}".as_slice(),
                "invalid character 'x' looking for beginning of object key string",
            ),
            (
                b"[1,]",
                "invalid character ']' looking for beginning of value",
            ),
            (
                b"trux",
                "invalid character 'x' in literal true (expecting 'e')",
            ),
            (b"\"\\q\"", "invalid character 'q' in string escape code"),
        ] {
            assert_eq!(decode(bytes).unwrap_err(), message);
        }
    }
    #[test]
    fn scalar_lookahead_preserves_body_failures_but_complete_objects_finish() {
        struct Fails(std::io::Cursor<&'static [u8]>);
        impl Read for Fails {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.read(b)?;
                if n == 0 {
                    Err(std::io::Error::other("fixture read cause"))
                } else {
                    Ok(n)
                }
            }
        }
        assert_eq!(
            decode(Fails(std::io::Cursor::new(b"null"))).unwrap_err(),
            "fixture read cause"
        );
        assert!(matches!(
            decode(Fails(std::io::Cursor::new(b"{}"))).unwrap(),
            Node::Object(_)
        ));
    }
    #[test]
    fn depth_limit_and_ignored_tree_cleanup_are_iterative() {
        let input = [b"[".repeat(10_000), b"0".to_vec(), b"]".repeat(10_000)].concat();
        decode(input.as_slice()).unwrap().discard();
        let too_deep = b"[".repeat(10_001);
        assert_eq!(
            decode(too_deep.as_slice()).unwrap_err(),
            "invalid character '[' exceeded max depth"
        );
        let partial = [
            b"[".repeat(10_000),
            b"0".to_vec(),
            b"]".repeat(9_999),
            b",?]".to_vec(),
        ]
        .concat();
        assert!(decode(partial.as_slice()).is_err());
    }
}
