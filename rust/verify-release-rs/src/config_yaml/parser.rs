//! Owned events from the pinned libyaml port. All raw pointers stay here.
use super::tree::{Kind, Node};
use crate::compat::Diagnostic;
use std::{
    collections::{HashSet, VecDeque},
    ffi::CStr,
    mem::MaybeUninit,
};
use unsafe_libyaml_norway as unsafe_sys;

pub(super) enum Event {
    Node(Node, String),
    Alias(String, usize),
    End,
    Finished,
    Other,
}

// The input reference outlives the parser's string reader. The Box keeps its
// self-referential reader context at the address supplied during setup.
pub(super) struct Parser<'a> {
    state: Box<unsafe_sys::yaml_parser_t>,
    _input: &'a [u8],
}
struct OwnedEvent(unsafe_sys::yaml_event_t);
struct OwnedToken(unsafe_sys::yaml_token_t);
impl Drop for OwnedToken {
    fn drop(&mut self) {
        // SAFETY: Only successful scans construct this owner. No token fields
        // escape it, and every produced token is deleted exactly once.
        unsafe { unsafe_sys::yaml_token_delete(&mut self.0) }
    }
}
impl Drop for OwnedEvent {
    fn drop(&mut self) {
        // SAFETY: Only successful parse results construct this owner; every
        // event is deleted once, after its active union data has been copied.
        unsafe { unsafe_sys::yaml_event_delete(&mut self.0) }
    }
}
// SAFETY: Callers pass a null optional field or a NUL-terminated libyaml field
// belonging to the live parser/event. The returned String owns its contents.
unsafe fn string(ptr: *const u8) -> Result<String, Diagnostic> {
    if ptr.is_null() {
        return Ok(String::new());
    }
    let bytes = unsafe { CStr::from_ptr(ptr.cast()).to_bytes() };
    utf8(bytes)
}
fn utf8(bytes: &[u8]) -> Result<String, Diagnostic> {
    String::from_utf8(bytes.to_vec()).map_err(|_| "yaml: invalid parser UTF-8 output".into())
}
fn tag(full: String) -> String {
    full.strip_prefix("tag:yaml.org,2002:")
        .map_or_else(|| full.clone(), |suffix| format!("!!{suffix}"))
}
fn problem(line: u64, message: &str) -> Diagnostic {
    if line == 0 {
        format!("yaml: {message}").into()
    } else {
        format!("yaml: line {line}: {message}").into()
    }
}
impl<'a> Parser<'a> {
    pub fn new(input: &'a [u8]) -> Result<Self, Diagnostic> {
        Self::check_version(input)?;
        Self::from_input(input)
    }
    // yaml.v3's scanner keeps two tokens ahead for comment association before
    // exposing the current token (scannerc.go:657). A later scanner error can
    // therefore precede a directive error. The public scanner runs separately
    // from event parsing, retaining ownership of every prefetched token.
    fn check_version(input: &'a [u8]) -> Result<(), Diagnostic> {
        let mut scanner = Self::from_input(input)?;
        let mut version_seen = false;
        let mut handles = HashSet::new();
        let mut tokens: VecDeque<OwnedToken> = VecDeque::new();
        loop {
            while tokens.len() < 3
                && !tokens
                    .back()
                    .is_some_and(|token| token.0.type_ == unsafe_sys::YAML_STREAM_END_TOKEN)
            {
                let mut storage = MaybeUninit::<unsafe_sys::yaml_token_t>::uninit();
                // SAFETY: scanner owns initialized, stable state and borrowed
                // input. Only successful scans construct initialized owners.
                unsafe {
                    if unsafe_sys::yaml_parser_scan(&mut *scanner.state, storage.as_mut_ptr()).fail
                    {
                        return Err(scanner.error());
                    }
                    tokens.push_back(OwnedToken(storage.assume_init()));
                }
            }
            let Some(token) = tokens.pop_front() else {
                return Ok(());
            };
            // SAFETY: the live owned token's discriminant selects every union
            // field read below. Copied fields outlive token deletion.
            unsafe {
                match token.0.type_ {
                    unsafe_sys::yaml_token_type_t::YAML_STREAM_START_TOKEN => (),
                    unsafe_sys::yaml_token_type_t::YAML_VERSION_DIRECTIVE_TOKEN => {
                        if version_seen {
                            // An earlier duplicate directive wins over the
                            // second directive's version. Let parsing report it.
                            return Ok(());
                        }
                        version_seen = true;
                        let version = token.0.data.version_directive;
                        if version.major != 1 || version.minor != 1 {
                            return Err(problem(
                                token.0.start_mark.line,
                                "found incompatible YAML document",
                            ));
                        }
                    }
                    unsafe_sys::yaml_token_type_t::YAML_TAG_DIRECTIVE_TOKEN => {
                        let handle = string(token.0.data.tag_directive.handle)?;
                        if !handles.insert(handle) {
                            // Likewise, an earlier duplicate TAG must not be
                            // replaced by a later incompatible YAML directive.
                            return Ok(());
                        }
                    }
                    _ => return Ok(()),
                }
            }
        }
    }
    fn from_input(input: &'a [u8]) -> Result<Self, Diagnostic> {
        let mut state = Box::<unsafe_sys::yaml_parser_t>::new_uninit();
        // SAFETY: The allocation is correctly sized/aligned and remains at this
        // address until deletion. initialize writes the entire parser state.
        // input stays borrowed until Drop; encoding remains auto-detected.
        let state = unsafe {
            if unsafe_sys::yaml_parser_initialize(state.as_mut_ptr()).fail {
                return Err("yaml: cannot initialize parser".into());
            }
            unsafe_sys::yaml_parser_set_input_string(
                state.as_mut_ptr(),
                input.as_ptr(),
                input.len() as u64,
            );
            state.assume_init()
        };
        Ok(Self {
            state,
            _input: input,
        })
    }
    fn error(&self) -> Diagnostic {
        let state = &*self.state;
        let line = if state.context_mark.line != 0 {
            state.context_mark.line
        } else {
            state.problem_mark.line
        };
        let line = line + u64::from(line != 0 && state.error == unsafe_sys::YAML_SCANNER_ERROR);
        // SAFETY: problem is null or a static/library-owned diagnostic valid
        // throughout the initialized parser's lifetime. We copy before Drop.
        let message = unsafe { string(state.problem.cast()) }
            .unwrap_or_else(|_| "unknown problem parsing YAML content".into());
        problem(
            line,
            if message.is_empty() {
                "unknown problem parsing YAML content"
            } else {
                &message
            },
        )
    }
    pub fn next(&mut self) -> Result<Event, Diagnostic> {
        let mut storage = MaybeUninit::<unsafe_sys::yaml_event_t>::uninit();
        // SAFETY: state is initialized, exclusively borrowed, and never moved.
        // A successful parse initializes storage. The owner frees its fields
        // on every return, including conversion errors and early document end.
        unsafe {
            if self.state.error != unsafe_sys::YAML_NO_ERROR
                || unsafe_sys::yaml_parser_parse(&mut *self.state, storage.as_mut_ptr()).fail
            {
                return Err(self.error());
            }
            let event = OwnedEvent(storage.assume_init());
            let raw = &event.0;
            let line = raw.start_mark.line as usize + 1;
            let (kind, value, anchor, full_tag, quoted) = match raw.type_ {
                unsafe_sys::YAML_DOCUMENT_END_EVENT | unsafe_sys::YAML_STREAM_END_EVENT => {
                    return Ok(Event::Finished);
                }
                unsafe_sys::YAML_SEQUENCE_END_EVENT | unsafe_sys::YAML_MAPPING_END_EVENT => {
                    return Ok(Event::End);
                }
                unsafe_sys::YAML_ALIAS_EVENT => {
                    return Ok(Event::Alias(string(raw.data.alias.anchor)?, line));
                }
                unsafe_sys::YAML_SCALAR_EVENT => {
                    let scalar = raw.data.scalar;
                    let bytes = std::slice::from_raw_parts(scalar.value, scalar.length as usize);
                    (
                        Kind::Scalar,
                        utf8(bytes)?,
                        string(scalar.anchor)?,
                        string(scalar.tag)?,
                        scalar.style != unsafe_sys::YAML_PLAIN_SCALAR_STYLE,
                    )
                }
                unsafe_sys::YAML_SEQUENCE_START_EVENT => {
                    let seq = raw.data.sequence_start;
                    (
                        Kind::Seq(Vec::new()),
                        String::new(),
                        string(seq.anchor)?,
                        string(seq.tag)?,
                        false,
                    )
                }
                unsafe_sys::YAML_MAPPING_START_EVENT => {
                    let map = raw.data.mapping_start;
                    (
                        Kind::Map(Vec::new()),
                        String::new(),
                        string(map.anchor)?,
                        string(map.tag)?,
                        false,
                    )
                }
                unsafe_sys::YAML_DOCUMENT_START_EVENT | unsafe_sys::YAML_STREAM_START_EVENT => {
                    return Ok(Event::Other);
                }
                _ => return Err("yaml: invalid parser event".into()),
            };
            Ok(Event::Node(
                Node {
                    kind,
                    value,
                    tag: tag(full_tag),
                    quoted,
                    line,
                },
                anchor,
            ))
        }
    }
}
impl Drop for Parser<'_> {
    fn drop(&mut self) {
        // SAFETY: this owner has exclusive access to the initialized parser;
        // its allocation and borrowed input are still alive during deletion.
        unsafe { unsafe_sys::yaml_parser_delete(&mut *self.state) }
    }
}
