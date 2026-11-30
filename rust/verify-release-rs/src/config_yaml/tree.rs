//! Alias-preserving first-document graph; schema decoding visits it separately.
use super::parser::{Event, Parser};
use crate::compat::Diagnostic;
use std::collections::HashMap;

pub(super) enum Kind {
    Scalar,
    Seq(Vec<usize>),
    Map(Vec<(usize, usize)>),
    Alias(usize),
}
pub(super) struct Node {
    pub kind: Kind,
    pub value: String,
    pub tag: String,
    pub quoted: bool,
    pub line: usize,
}
impl Node {
    pub fn discriminant(&self) -> u8 {
        match self.kind {
            Kind::Scalar => 1,
            Kind::Seq(_) => 2,
            Kind::Map(_) => 3,
            Kind::Alias(_) => 4,
        }
    }
    pub fn tag_or<'a>(&'a self, default: &'a str) -> &'a str {
        if self.tag.is_empty() || self.tag == "!" {
            default
        } else {
            &self.tag
        }
    }
    pub fn is_merge(&self) -> bool {
        matches!(self.kind, Kind::Scalar)
            && self.value == "<<"
            && (self.tag == "!!merge" || (matches!(self.tag.as_str(), "" | "!") && !self.quoted))
    }
}
pub(super) struct Document {
    pub nodes: Vec<Node>,
    pub root: Option<usize>,
}
struct Frame {
    id: usize,
    key: Option<usize>,
}
impl Document {
    pub fn parse(data: &[u8]) -> Result<Self, Diagnostic> {
        let mut parser = Parser::new(data)?;
        let mut document = Self {
            nodes: Vec::new(),
            root: None,
        };
        let mut stack: Vec<Frame> = Vec::new();
        let mut anchors = HashMap::new();
        loop {
            let (node, anchor) = match parser.next()? {
                Event::Finished => break,
                Event::Other => continue,
                Event::End => {
                    stack.pop();
                    continue;
                }
                Event::Node(node, anchor) => (node, anchor),
                Event::Alias(name, line) => {
                    let Some(&target) = anchors.get(&name) else {
                        return Err(format!("yaml: unknown anchor '{name}' referenced").into());
                    };
                    (
                        Node {
                            kind: Kind::Alias(target),
                            value: name,
                            tag: String::new(),
                            quoted: false,
                            line,
                        },
                        String::new(),
                    )
                }
            };
            let id = document.nodes.len();
            let container = matches!(node.kind, Kind::Seq(_) | Kind::Map(_));
            document.nodes.push(node);
            if !anchor.is_empty() {
                anchors.insert(anchor, id);
            }
            if let Some(frame) = stack.last_mut() {
                match &mut document.nodes[frame.id].kind {
                    Kind::Seq(items) => items.push(id),
                    Kind::Map(fields) => {
                        if let Some(key) = frame.key.take() {
                            fields.push((key, id));
                        } else {
                            frame.key = Some(id);
                        }
                    }
                    _ => return Err("yaml: invalid collection event".into()),
                }
            } else {
                document.root = Some(id);
            }
            if container {
                stack.push(Frame { id, key: None });
            }
        }
        Ok(document)
    }
}
