//! YAML !!binary values are Go strings, including non-UTF-8 filename bytes.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfigString(Vec<u8>);

impl ConfigString {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
impl From<Vec<u8>> for ConfigString {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}
impl From<String> for ConfigString {
    fn from(value: String) -> Self {
        Self(value.into_bytes())
    }
}
impl From<&str> for ConfigString {
    fn from(value: &str) -> Self {
        Self(value.as_bytes().to_vec())
    }
}
impl AsRef<[u8]> for ConfigString {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}
impl PartialEq<&str> for ConfigString {
    fn eq(&self, other: &&str) -> bool {
        self.0 == other.as_bytes()
    }
}
impl PartialEq<str> for ConfigString {
    fn eq(&self, other: &str) -> bool {
        self.0 == other.as_bytes()
    }
}
impl<'de> Deserialize<'de> for ConfigString {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        String::deserialize(de).map(Self::from)
    }
}
impl Serialize for ConfigString {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // encoding/json replaces each invalid byte, including incomplete UTF-8.
        let mut text = String::new();
        let mut bytes = self.0.as_slice();
        while !bytes.is_empty() {
            match std::str::from_utf8(bytes) {
                Ok(valid) => {
                    text.push_str(valid);
                    break;
                }
                Err(error) => {
                    // INFALLIBLE: valid_up_to identifies a validated UTF-8 prefix.
                    text.push_str(
                        std::str::from_utf8(&bytes[..error.valid_up_to()])
                            .expect("validated UTF-8 prefix"),
                    );
                    text.push('\u{fffd}');
                    bytes = &bytes[error.valid_up_to() + 1..];
                }
            }
        }
        serializer.serialize_str(&text)
    }
}
