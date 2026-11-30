//! Closed GitHub response schemas over the Go byte scanner. Object members
//! stay ordered and repeated: encoding/json applies them in wire order.
use crate::compat::Diagnostic;

#[derive(Debug)]
pub(crate) enum Node {
    Null,
    Bool,
    Number(String),
    String(String, Vec<u8>),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

// A fatal custom field decoder can stop before later deeply nested members.
// Drain those unvisited members iteratively too, including remaining elements
// of the enclosing slice. Vec::IntoIter's normal drop would recurse through Node.
pub(crate) struct Fields(std::vec::IntoIter<(String, Node)>);
impl Iterator for Fields {
    type Item = (String, Node);
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }
}
impl Drop for Fields {
    fn drop(&mut self) {
        for (_, value) in self.0.by_ref() {
            value.discard();
        }
    }
}
pub(crate) struct Elements(std::vec::IntoIter<Node>);
impl Iterator for Elements {
    type Item = Node;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for Elements {}
impl Drop for Elements {
    fn drop(&mut self) {
        for value in self.0.by_ref() {
            value.discard();
        }
    }
}

#[derive(Default)]
pub(crate) struct Context {
    structure: &'static str,
    path: String,
}
impl Context {
    pub(crate) fn field(&self, structure: &'static str, name: &str) -> Self {
        Self {
            structure,
            path: if self.path.is_empty() {
                name.into()
            } else {
                format!("{}.{name}", self.path)
            },
        }
    }
    fn display(&self) -> String {
        if self.path.is_empty() {
            String::new()
        } else {
            format!("{}.{}", self.structure, self.path)
        }
    }
}

impl Node {
    /// Unknown values may legally nest 10,000 levels. Release their children
    /// iteratively instead of recursively dropping an ignored response subtree.
    pub(crate) fn discard(self) {
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            match node {
                Self::Array(values) => pending.extend(values),
                Self::Object(fields) => pending.extend(fields.into_iter().map(|(_, value)| value)),
                _ => (),
            }
        }
    }
    fn rejected(self, context: &Context, ty: &str) -> Diagnostic {
        let error = self.mismatch(context, ty);
        self.discard();
        error
    }
    fn kind(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool => "bool".into(),
            Self::Number(n) => format!("number {n}"),
            Self::String(..) => "string".into(),
            Self::Array(_) => "array".into(),
            Self::Object(_) => "object".into(),
        }
    }
    pub(crate) fn mismatch(&self, context: &Context, ty: &str) -> Diagnostic {
        let field = context.display();
        let target = if field.is_empty() {
            "Go value".into()
        } else {
            format!("Go struct field {field}")
        };
        format!(
            "json: cannot unmarshal {} into {target} of type {ty}",
            self.kind()
        )
        .into()
    }
    pub(crate) fn object(self, field: &Context, ty: &str) -> Result<Fields, Diagnostic> {
        match self {
            Self::Null => Ok(Fields(Vec::new().into_iter())),
            Self::Object(fields) => Ok(Fields(fields.into_iter())),
            other => Err(other.rejected(field, ty)),
        }
    }
    pub(crate) fn array(self, field: &Context, ty: &str) -> Result<Elements, Diagnostic> {
        match self {
            Self::Null => Ok(Elements(Vec::new().into_iter())),
            Self::Array(values) => Ok(Elements(values.into_iter())),
            other => Err(other.rejected(field, ty)),
        }
    }
    pub(crate) fn string(
        self,
        destination: &mut String,
        field: &Context,
    ) -> Result<(), Diagnostic> {
        match self {
            Self::Null => Ok(()),
            Self::String(s, _) => {
                *destination = s;
                Ok(())
            }
            other => Err(other.rejected(field, "string")),
        }
    }
    pub(crate) fn integer(self, destination: &mut i64, field: &Context) -> Result<(), Diagnostic> {
        match self {
            Self::Null => Ok(()),
            Self::Number(ref n) => match n.parse() {
                Ok(n) => {
                    *destination = n;
                    Ok(())
                }
                Err(_) => Err(self.mismatch(field, "int64")),
            },
            other => Err(other.rejected(field, "int64")),
        }
    }
    pub(crate) fn timestamp(self, destination: &mut Option<Vec<u8>>) -> Result<(), Diagnostic> {
        match self {
            Self::Null => Ok(()),
            // time.Time.UnmarshalJSON strips quotes without unescaping them.
            Self::String(_, s) => {
                super::verifier::parse_time(Some(&s))?;
                *destination = Some(s);
                Ok(())
            }
            other => {
                other.discard();
                Err("Time.UnmarshalJSON: input is not a JSON string".into())
            }
        }
    }
}

pub(crate) trait Response: Default {
    fn project(
        node: Node,
        destination: &mut Self,
        context: &Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic>;
}

pub(crate) fn record(
    first: &mut Option<Diagnostic>,
    result: Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    if let Err(error) = result {
        // encoding/json saves the first field type error, but a subsequent
        // UnmarshalJSON error (time.Time) aborts and supersedes it.
        if !error.as_bytes().starts_with(b"json: cannot unmarshal ") {
            return Err(error);
        }
        if first.is_none() {
            *first = Some(error);
        }
    }
    Ok(())
}

pub(crate) fn decode<T: Response>(reader: impl std::io::Read) -> Result<T, Diagnostic> {
    let node = crate::json_wire::decode(reader)?;
    let (mut result, mut first) = (T::default(), None);
    T::project(node, &mut result, &Context::default(), &mut first)?;
    first.map_or(Ok(result), Err)
}

pub(crate) fn field(name: &str) -> String {
    // Go's JSON field matcher folds case, including Kelvin sign and long s.
    name.chars()
        .map(|c| match c {
            '\u{212a}' => 'k',
            '\u{17f}' => 's',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn time_year_error(value: &str) -> Diagnostic {
    let quoted = crate::compat::quote(value.as_bytes());
    format!(
        "parsing time {quoted} as \"2006-01-02T15:04:05Z07:00\": cannot parse {quoted} as \"2006\""
    )
    .into()
}
