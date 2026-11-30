//! Generic merge-key decoding follows yaml.v3 decode.go:767–863,959–994.
use super::{
    Decoder, Output,
    merge_key::{Key, Value},
    resolve,
    tree::Kind,
};
use crate::{
    compat::{self, Diagnostic},
    config_string::ConfigString,
};
use std::collections::HashSet;

impl Decoder<'_> {
    pub(super) fn finish_merge(
        &mut self,
        fields: &[(usize, usize)],
        merge: Option<usize>,
        out: &mut Output<'_>,
    ) -> Result<(), Diagnostic> {
        if let Some(merge) = merge {
            let own_fields = self.merged_fields.is_none();
            if own_fields {
                // Install before decoding keys: nested generic maps inherit
                // this very set, just as decode.go's map[interface{}]bool does.
                self.merged_fields = Some(HashSet::new());
            }
            let result = (|| {
                if own_fields {
                    for &(key, _) in fields {
                        let mut value = Value::default();
                        if self.unmarshal(key, &mut Output::Interface(&mut value))? {
                            let key = Self::merge_key(&value);
                            self.merged_fields.as_mut().unwrap().insert(key);
                        }
                    }
                }
                self.merge(merge, out)
            })();
            if own_fields {
                self.merged_fields = None;
            }
            result?;
        }
        Ok(())
    }
    // yaml.v3 uses map[interface{}]bool here. It panics on an otherwise valid
    // collection key; fatal descendants must be decoded before that operation.
    fn merge_key(value: &Value) -> Key {
        value.key().unwrap_or_else(|| {
            panic!(
                "runtime error: hash of unhashable type {}",
                value.unhashable_type()
            )
        })
    }
    pub(super) fn interface_mapping(
        &mut self,
        fields: &[(usize, usize)],
        out: &mut Output<'_>,
    ) -> Result<bool, Diagnostic> {
        let Output::Interface(value) = out else {
            unreachable!()
        };
        if !matches!(&**value, Value::Map { .. }) {
            // isStringMap tests each key's ShortTag, without unmarshalling it.
            let strings = fields.iter().all(|&(key, _)| self.string_key(key));
            **value = Value::Map {
                strings,
                entries: Vec::new(),
            };
        }
        let Value::Map { strings, .. } = &**value else {
            unreachable!()
        };
        let strings = *strings;
        let mut inherited = self.merged_fields.take();
        let mut merge = None;
        for &(key, child) in fields {
            if self.doc.nodes[key].is_merge() {
                merge = Some(child);
                continue;
            }
            let mut key_value = Value::default();
            if strings {
                let mut name = ConfigString::default();
                if !self.unmarshal(key, &mut Output::String(&mut name))? {
                    continue;
                }
                key_value = Value::Scalar(
                    Key::String(name.as_bytes().to_vec()),
                    compat::quote(name.as_bytes()),
                );
            } else if !self.unmarshal(key, &mut Output::Interface(&mut key_value))? {
                continue;
            }
            // Go consults mergedFields before rejecting a map/slice key.
            let map_key = if let Some(seen) = &mut inherited {
                let key = Self::merge_key(&key_value);
                if !seen.insert(key.clone()) {
                    continue;
                }
                key
            } else if let Some(key) = key_value.key() {
                key
            } else {
                return Err(format!("invalid map key: {}", key_value.go_debug()).into());
            };
            let mut child_value = Value::default();
            if self.unmarshal(child, &mut Output::Interface(&mut child_value))? {
                let Output::Interface(value) = &mut *out else {
                    unreachable!()
                };
                let Value::Map { entries, .. } = &mut **value else {
                    unreachable!()
                };
                if let Some(entry) = entries.iter_mut().find(|(key, _, _)| *key == map_key) {
                    entry.1 = key_value.go_debug();
                    entry.2 = child_value;
                } else {
                    entries.push((map_key, key_value.go_debug(), child_value));
                }
            }
        }
        self.merged_fields = inherited;
        self.finish_merge(fields, merge, out)?;
        Ok(true)
    }
    fn string_key(&self, mut id: usize) -> bool {
        loop {
            let node = &self.doc.nodes[id];
            if let Kind::Alias(target) = &node.kind {
                id = *target;
                continue;
            }
            return match &node.kind {
                Kind::Scalar => {
                    if node.tag == "!!str" || node.quoted && matches!(node.tag.as_str(), "" | "!") {
                        true
                    } else if !matches!(node.tag.as_str(), "" | "!") {
                        node.tag == "!!merge"
                    } else {
                        // ShortTag resolves the tag without decoding !!binary.
                        resolve::scalar(node)
                            .is_ok_and(|v| matches!(v.tag.as_str(), "!!str" | "!!merge"))
                    }
                }
                Kind::Map(_) | Kind::Seq(_) => matches!(node.tag.as_str(), "!!str" | "!!merge"),
                Kind::Alias(_) => unreachable!(),
            };
        }
    }
}
