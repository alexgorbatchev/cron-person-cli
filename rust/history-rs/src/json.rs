//! Go encoding/json scanner contract. Validation is iterative, byte-oriented and
//! capped at Go's 10,000 containers; serde handles the validated field values.
use crate::history::{Error, Result};
#[derive(Clone, Copy)]
enum State {
    Begin,
    Array,
    Key(bool),
    End,
    Top,
    String,
    Escape,
    Unicode(u8),
    Negative,
    Integer,
    Zero,
    Dot,
    Fraction,
    Exponent,
    ExponentSign,
    Digits,
    Literal(&'static [u8], usize),
}
#[derive(Clone, Copy)]
enum Container {
    Key,
    Value,
    Array,
}
struct Scanner {
    state: State,
    stack: Vec<Container>,
    top: bool,
}
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}
fn invalid(b: u8, context: &str) -> Error {
    let quoted = match b {
        b'\'' => "\\'".into(),
        b'"' => "\"".into(),
        b'\\' => "\\\\".into(),
        7 => "\\a".into(),
        8 => "\\b".into(),
        9 => "\\t".into(),
        10 => "\\n".into(),
        11 => "\\v".into(),
        12 => "\\f".into(),
        13 => "\\r".into(),
        0..=31 | 127 => format!("\\x{b:02x}"),
        128..=160 | 173 => format!("\\u{b:04x}"),
        _ => (b as char).to_string(),
    };
    Error::new(format!("invalid character '{quoted}' {context}"))
}
impl Scanner {
    fn step(&mut self, b: u8) -> Result<()> {
        loop {
            self.state = match self.state {
                State::Array if space(b) => return Ok(()),
                State::Array if b == b']' => State::End,
                State::Array => {
                    self.state = State::Begin;
                    continue;
                }
                State::Begin => {
                    if space(b) {
                        return Ok(());
                    }
                    match b {
                        b'{' | b'[' => {
                            self.stack.push(if b == b'{' {
                                Container::Key
                            } else {
                                Container::Array
                            });
                            if self.stack.len() > 10000 {
                                return Err(invalid(b, "exceeded max depth"));
                            }
                            if b == b'{' {
                                State::Key(true)
                            } else {
                                State::Array
                            }
                        }
                        b'"' => State::String,
                        b'-' => State::Negative,
                        b'0' => State::Zero,
                        b'1'..=b'9' => State::Integer,
                        b't' => State::Literal(b"true", 1),
                        b'f' => State::Literal(b"false", 1),
                        b'n' => State::Literal(b"null", 1),
                        _ => return Err(invalid(b, "looking for beginning of value")),
                    }
                }
                State::Key(empty) => {
                    if space(b) {
                        return Ok(());
                    }
                    if empty && b == b'}' {
                        *self.stack.last_mut().expect("object") = Container::Value;
                        self.state = State::End;
                        continue;
                    }
                    if b != b'"' {
                        return Err(invalid(b, "looking for beginning of object key string"));
                    }
                    State::String
                }
                State::End => {
                    if self.stack.is_empty() {
                        self.top = true;
                        self.state = State::Top;
                        continue;
                    }
                    if space(b) {
                        return Ok(());
                    }
                    match self.stack.last_mut().expect("container") {
                        c @ Container::Key => {
                            if b != b':' {
                                return Err(invalid(b, "after object key"));
                            }
                            *c = Container::Value;
                            State::Begin
                        }
                        Container::Value if b == b',' => {
                            *self.stack.last_mut().unwrap() = Container::Key;
                            State::Key(false)
                        }
                        Container::Array if b == b',' => State::Begin,
                        Container::Value if b == b'}' => {
                            self.pop();
                            return Ok(());
                        }
                        Container::Array if b == b']' => {
                            self.pop();
                            return Ok(());
                        }
                        Container::Value => return Err(invalid(b, "after object key:value pair")),
                        Container::Array => return Err(invalid(b, "after array element")),
                    }
                }
                State::Top => {
                    if !space(b) {
                        return Err(invalid(b, "after top-level value"));
                    }
                    return Ok(());
                }
                State::String => match b {
                    b'"' => State::End,
                    b'\\' => State::Escape,
                    0..=31 => return Err(invalid(b, "in string literal")),
                    _ => State::String,
                },
                State::Escape => match b {
                    b'b' | b'f' | b'n' | b'r' | b't' | b'\\' | b'/' | b'"' => State::String,
                    b'u' => State::Unicode(4),
                    _ => return Err(invalid(b, "in string escape code")),
                },
                State::Unicode(n) => {
                    if !b.is_ascii_hexdigit() {
                        return Err(invalid(b, "in \\u hexadecimal character escape"));
                    }
                    if n == 1 {
                        State::String
                    } else {
                        State::Unicode(n - 1)
                    }
                }
                State::Negative => match b {
                    b'0' => State::Zero,
                    b'1'..=b'9' => State::Integer,
                    _ => return Err(invalid(b, "in numeric literal")),
                },
                State::Integer if b.is_ascii_digit() => State::Integer,
                State::Integer => {
                    self.state = State::Zero;
                    continue;
                }
                State::Zero => match b {
                    b'.' => State::Dot,
                    b'e' | b'E' => State::Exponent,
                    _ => {
                        self.state = State::End;
                        continue;
                    }
                },
                State::Dot => {
                    if b.is_ascii_digit() {
                        State::Fraction
                    } else {
                        return Err(invalid(b, "after decimal point in numeric literal"));
                    }
                }
                State::Fraction if b.is_ascii_digit() => State::Fraction,
                State::Fraction => match b {
                    b'e' | b'E' => State::Exponent,
                    _ => {
                        self.state = State::End;
                        continue;
                    }
                },
                State::Exponent if b == b'+' || b == b'-' => State::ExponentSign,
                State::Exponent => {
                    self.state = State::ExponentSign;
                    continue;
                }
                State::ExponentSign => {
                    if b.is_ascii_digit() {
                        State::Digits
                    } else {
                        return Err(invalid(b, "in exponent of numeric literal"));
                    }
                }
                State::Digits if b.is_ascii_digit() => State::Digits,
                State::Digits => {
                    self.state = State::End;
                    continue;
                }
                State::Literal(literal, i) => {
                    if b != literal[i] {
                        return Err(invalid(
                            b,
                            &format!(
                                "in literal {} (expecting '{}')",
                                std::str::from_utf8(literal).unwrap(),
                                literal[i] as char
                            ),
                        ));
                    }
                    if i + 1 == literal.len() {
                        State::End
                    } else {
                        State::Literal(literal, i + 1)
                    }
                }
            };
            // An empty array's closing bracket must be consumed by End.
            if matches!(self.state, State::End) && b == b']' {
                continue;
            }
            return Ok(());
        }
    }
    fn pop(&mut self) {
        self.stack.pop();
        if self.stack.is_empty() {
            self.state = State::Top;
            self.top = true;
        } else {
            self.state = State::End;
        }
    }
}
pub(crate) fn validate(bytes: &[u8]) -> Result<()> {
    let mut scanner = Scanner {
        state: State::Begin,
        stack: Vec::new(),
        top: false,
    };
    for &b in bytes {
        scanner.step(b)?;
    }
    if scanner.top {
        return Ok(());
    }
    scanner.step(b' ')?;
    if scanner.top {
        Ok(())
    } else {
        Err(Error::new("unexpected end of JSON input"))
    }
}
