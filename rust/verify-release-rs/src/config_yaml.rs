//! yaml.v3 schema projection, derived from decode.go (LICENSE-YAML).
//! The event parser owns YAML syntax; this layer owns Go's decoding semantics.
mod generic;
mod merge_key;
#[cfg(test)]
mod merge_regressions;
mod parser;
mod resolve;
#[cfg(test)]
mod review_regressions;
mod tree;

use crate::{
    compat::{self, Diagnostic},
    config_string::ConfigString,
    verifier::{Build, Config},
};
use merge_key::{Key, Value};
use std::collections::HashSet;
use tree::{Document, Kind};

const BUILD: &str = r#"struct { Binary string "yaml:\"binary\""; Goos []string "yaml:\"goos\""; Goarch []string "yaml:\"goarch\"" }"#;

enum Output<'a> {
    Config(&'a mut Config),
    Build(&'a mut Build),
    Builds(&'a mut Vec<Build>),
    String(&'a mut ConfigString),
    Strings(&'a mut Option<Vec<ConfigString>>),
    Interface(&'a mut Value),
}
impl Output<'_> {
    fn name(&self) -> String {
        match self {
            Self::Config(_) => "main.goreleaserConfig".into(),
            Self::Build(_) => BUILD.into(),
            Self::Builds(_) => format!("[]{BUILD}"),
            Self::String(_) => "string".into(),
            Self::Strings(_) => "[]string".into(),
            Self::Interface(_) => "interface {}".into(),
        }
    }
}
struct Decoder<'a> {
    doc: &'a Document,
    errors: Vec<Diagnostic>,
    active_aliases: HashSet<usize>,
    merged_fields: Option<HashSet<Key>>,
    decode_count: usize,
    alias_count: usize,
    alias_depth: usize,
}
impl<'a> Decoder<'a> {
    fn new(doc: &'a Document) -> Self {
        Self {
            doc,
            errors: Vec::new(),
            active_aliases: HashSet::new(),
            merged_fields: None,
            decode_count: 1,
            alias_count: 0,
            alias_depth: 0,
        }
    }
    fn tick(&mut self) -> Result<(), Diagnostic> {
        self.decode_count += 1;
        self.alias_count += usize::from(self.alias_depth > 0);
        let allowed = if self.decode_count <= 400_000 {
            0.99
        } else if self.decode_count >= 4_000_000 {
            0.10
        } else {
            0.99 - 0.89 * ((self.decode_count - 400_000) as f64 / 3_600_000.0)
        };
        if self.alias_count > 100
            && self.decode_count > 1000
            && self.alias_count as f64 / self.decode_count as f64 > allowed
        {
            return Err("document contains excessive aliasing".into());
        }
        Ok(())
    }
    fn type_error(&mut self, id: usize, tag: &str, out: &Output<'_>) {
        let node = &self.doc.nodes[id];
        let mut bytes = format!("line {}: cannot unmarshal {tag}", node.line).into_bytes();
        if tag != "!!map" && tag != "!!seq" {
            bytes.extend_from_slice(b" ");
            bytes.push(96);
            if node.value.len() > 10 {
                bytes.extend_from_slice(&node.value.as_bytes()[..7]);
                bytes.extend_from_slice(b"...");
            } else {
                bytes.extend_from_slice(node.value.as_bytes());
            }
            bytes.push(96);
        }
        bytes.extend_from_slice(format!(" into {}", out.name()).as_bytes());
        self.errors.push(bytes.into());
    }
    fn unmarshal(&mut self, id: usize, out: &mut Output<'_>) -> Result<bool, Diagnostic> {
        self.tick()?;
        let node = &self.doc.nodes[id];
        match &node.kind {
            Kind::Alias(target) => {
                if !self.active_aliases.insert(id) {
                    return Err(format!("anchor '{}' value contains itself", node.value).into());
                }
                self.alias_depth += 1;
                let result = self.unmarshal(*target, out);
                self.alias_depth -= 1;
                self.active_aliases.remove(&id);
                result
            }
            Kind::Scalar => {
                let scalar = resolve::scalar(node)?;
                if scalar.tag == "!!null" {
                    return Ok(Self::null(out));
                }
                if let Output::String(text) = out {
                    **text = scalar.bytes.into();
                    return Ok(true);
                }
                if let Output::Interface(value) = out {
                    **value = Value::scalar(scalar, self.decode_count);
                    return Ok(true);
                }
                self.type_error(id, &scalar.tag, out);
                Ok(false)
            }
            Kind::Seq(items) => match out {
                Output::Interface(value) => {
                    let mut values = Vec::new();
                    for &item in items {
                        let mut value = Value::default();
                        if self.unmarshal(item, &mut Output::Interface(&mut value))? {
                            values.push(value);
                        }
                    }
                    **value = Value::Seq(values);
                    Ok(true)
                }
                Output::Builds(builds) => {
                    builds.clear();
                    for &item in items {
                        let mut build = Build::default();
                        if self.unmarshal(item, &mut Output::Build(&mut build))? {
                            builds.push(build);
                        }
                    }
                    Ok(true)
                }
                Output::Strings(strings) => {
                    let mut result = Vec::new();
                    for &item in items {
                        let mut text = ConfigString::default();
                        if self.unmarshal(item, &mut Output::String(&mut text))? {
                            result.push(text);
                        }
                    }
                    **strings = Some(result);
                    Ok(true)
                }
                _ => {
                    self.type_error(id, node.tag_or("!!seq"), out);
                    Ok(false)
                }
            },
            Kind::Map(fields) => self.mapping(id, fields, out),
        }
    }
    fn null(out: &mut Output<'_>) -> bool {
        match out {
            Output::Interface(value) => {
                **value = Value::Null;
                true
            }
            Output::Builds(items) => {
                items.clear();
                true
            }
            Output::Strings(items) => {
                **items = None;
                true
            }
            _ => false,
        }
    }
    fn mapping(
        &mut self,
        id: usize,
        fields: &[(usize, usize)],
        out: &mut Output<'_>,
    ) -> Result<bool, Diagnostic> {
        let before = self.errors.len();
        for (i, &(key, _)) in fields.iter().enumerate() {
            let first = &self.doc.nodes[key];
            for &(later, _) in &fields[i + 1..] {
                let second = &self.doc.nodes[later];
                if first.discriminant() == second.discriminant() && first.value == second.value {
                    self.errors.push(
                        format!(
                            "line {}: mapping key {} already defined at line {}",
                            second.line,
                            compat::quote(second.value.as_bytes()),
                            first.line
                        )
                        .into(),
                    );
                }
            }
        }
        if self.errors.len() != before {
            return Ok(false);
        }
        if matches!(out, Output::Interface(_)) {
            return self.interface_mapping(fields, out);
        }
        if !matches!(out, Output::Config(_) | Output::Build(_)) {
            self.type_error(id, self.doc.nodes[id].tag_or("!!map"), out);
            return Ok(false);
        }
        let mut inherited = self.merged_fields.take();
        let mut done = HashSet::new();
        let mut merge = None;
        for &(key, value) in fields {
            if self.doc.nodes[key].is_merge() {
                merge = Some(value);
                continue;
            }
            let mut name = ConfigString::default();
            if !self.unmarshal(key, &mut Output::String(&mut name))? {
                continue;
            }
            if let Some(seen) = &mut inherited
                && !seen.insert(Key::String(name.as_bytes().to_vec()))
            {
                continue;
            }
            let field = matches!(
                (&*out, name.as_bytes()),
                (Output::Config(_), b"project_name" | b"builds")
                    | (Output::Build(_), b"binary" | b"goos" | b"goarch")
            );
            if !field {
                continue;
            }
            if !done.insert(name.as_bytes().to_vec()) {
                self.errors.push(Diagnostic::parts([
                    format!("line {}: field ", self.doc.nodes[key].line).as_bytes(),
                    name.as_bytes(),
                    format!(" already set in type {}", out.name()).as_bytes(),
                ]));
                continue;
            }
            match (&mut *out, name.as_bytes()) {
                (Output::Config(config), b"project_name") => {
                    self.unmarshal(value, &mut Output::String(&mut config.project_name))?;
                }
                (Output::Config(config), b"builds") => {
                    self.unmarshal(value, &mut Output::Builds(&mut config.builds))?;
                }
                (Output::Build(build), b"binary") => {
                    self.unmarshal(value, &mut Output::String(&mut build.binary))?;
                }
                (Output::Build(build), b"goos") => {
                    self.unmarshal(value, &mut Output::Strings(&mut build.goos))?;
                }
                (Output::Build(build), b"goarch") => {
                    self.unmarshal(value, &mut Output::Strings(&mut build.goarch))?;
                }
                _ => (),
            }
        }
        self.merged_fields = inherited;
        self.finish_merge(fields, merge, out)?;
        Ok(true)
    }
    fn merge(&mut self, id: usize, out: &mut Output<'_>) -> Result<(), Diagnostic> {
        let doc = self.doc;
        let map = |id: usize| matches!(doc.nodes[id].kind, Kind::Map(_));
        match &self.doc.nodes[id].kind {
            Kind::Map(_) => {
                self.unmarshal(id, out)?;
            }
            Kind::Alias(target) if map(*target) => {
                self.unmarshal(id, out)?;
            }
            Kind::Seq(items) => {
                for &item in items {
                    match &self.doc.nodes[item].kind {
                        Kind::Map(_) => (),
                        Kind::Alias(target) if map(*target) => (),
                        _ => {
                            return Err(
                                "map merge requires map or sequence of maps as the value".into()
                            );
                        }
                    }
                    self.unmarshal(item, out)?;
                }
            }
            _ => return Err("map merge requires map or sequence of maps as the value".into()),
        }
        Ok(())
    }
}
pub(crate) fn decode(data: &[u8]) -> Result<Config, Diagnostic> {
    let document = Document::parse(data)?;
    let mut config = Config::default();
    let Some(root) = document.root else {
        return Ok(config);
    };
    let mut decoder = Decoder::new(&document);
    decoder
        .unmarshal(root, &mut Output::Config(&mut config))
        .map_err(|error| error.context("yaml: "))?;
    if decoder.errors.is_empty() {
        return Ok(config);
    }
    let mut error = b"yaml: unmarshal errors:".to_vec();
    for item in decoder.errors {
        error.extend_from_slice(b"\n  ");
        error.extend_from_slice(item.as_bytes());
    }
    Err(error.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_precede_assignments_and_unknown_values_are_not_decoded() {
        assert_eq!(
            decode(b"unknown: one\nunknown: two\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 2: mapping key \"unknown\" already defined at line 1"
        );
        assert_eq!(
            decode(b"builds:\n- binary: one\n  binary: two\n").unwrap_err(),
            "yaml: unmarshal errors:\n  line 3: mapping key \"binary\" already defined at line 2"
        );
        assert_eq!(
            decode(b"project_name: p\nunknown: &a [*a]\n")
                .unwrap()
                .project_name,
            "p"
        );
    }
    #[test]
    fn scalar_spelling_null_and_binary_bytes_are_preserved() {
        let value = decode(
            b"project_name: !!binary /w==\nbuilds: [{binary: TRUE, goos: [01, false, null]}]\n",
        )
        .unwrap();
        assert_eq!(value.project_name.as_bytes(), b"\xff");
        assert_eq!(value.builds[0].binary, "TRUE");
        assert_eq!(
            value.builds[0].goos.as_deref(),
            Some(["01".into(), "false".into()].as_slice())
        );
    }
    #[test]
    fn merges_are_ordered_and_explicit_null_prevents_inheritance() {
        assert_eq!(decode(b"one: &one {project_name: first}\ntwo: &two {project_name: second}\n<<: [*one, *two]\n").unwrap().project_name, "first");
        assert!(
            decode(b"one: &one {project_name: inherited}\n<<: *one\nproject_name: null\n")
                .unwrap()
                .project_name
                .is_empty()
        );
    }
    #[test]
    fn visited_alias_cycles_and_invalid_merges_fail() {
        assert_eq!(
            decode(b"builds: &a [{<<: *a}]\n").unwrap_err(),
            "yaml: map merge requires map or sequence of maps as the value"
        );
        assert_eq!(
            decode(b"builds: [&a {<<: *a}]\n").unwrap_err(),
            "yaml: anchor 'a' value contains itself"
        );
        assert_eq!(
            decode(b"project_name: !!binary bad!\n").unwrap_err(),
            "yaml: !!binary value contains invalid base64 data"
        );
    }
}
