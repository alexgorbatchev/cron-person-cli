//! Cargo-only replay of the frozen POSIX CLI protocol.
//!
//! Matching and diff rendering follow rust-anything src/app.rs (snapshot
//! 09eb24537c81da2c02234e0248dda5163b716d02cb2de3508ea406d0461d6be6).
//! This finite TOML loader refuses features outside the recorded corpus. Timestamp
//! scanning implements its ASCII grammar and rejects ambiguous Unicode boundaries
//! or non-ASCII numeric text instead of introducing a broader normalization.

use sha2::{Digest as _, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

pub type Result<T> = io::Result<T>;

const CASES: usize = 556;
const APPROVED: usize = 18;
const CONFIG_SHA: &str = "18e971c7260102cfd4ddbf33bffa6f6e6dd155a385792277aa84116ccb5989b6";
const POLICY_SHA: &str = "070b1a941d540bc0fcc202e93b5424b7388c89a8cd9723a7d9b12bcadab68950";
const CORPUS_SHA: &str = "ecd7f203393dd685ca139117ef97f00188a1ae8abd1af20fc6870568760549bf";
const REQUEST_ENV: &str = "CRON_PERSON_CARGO_REPLAY_REQUEST";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn require(condition: bool, message: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path)?).map_err(invalid_json)
}

fn invalid_json(error: serde_json::Error) -> io::Error {
    invalid(format!("JSON: {error}"))
}

fn exact_keys(value: &Value, expected: &[&str]) -> Result<()> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("expected JSON object"))?;
    require(
        object.len() == expected.len() && expected.iter().all(|key| object.contains_key(*key)),
        format!("unsupported JSON fields: {value}"),
    )
}

fn strings(value: &Value) -> Result<Vec<String>> {
    value
        .as_array()
        .ok_or_else(|| invalid("expected string array"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid("expected string"))
        })
        .collect()
}

fn files(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, result: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            require(
                !kind.is_symlink(),
                format!("symlink in recorded corpus: {path:?}"),
            )?;
            if kind.is_dir() {
                walk(root, &path, result)?;
            } else {
                require(
                    kind.is_file(),
                    format!("non-regular corpus input: {path:?}"),
                )?;
                let name = path
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_str()
                    .ok_or_else(|| invalid("non-UTF-8 corpus path"))?
                    .replace('\\', "/");
                if name != "replay-report.md" {
                    result.insert(name, fs::read(&path)?);
                }
            }
        }
        Ok(())
    }
    let mut result = BTreeMap::new();
    walk(root, root, &mut result)?;
    Ok(result)
}

fn corpus_digest(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hash = Sha256::new();
    for (path, bytes) in files {
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    hex::encode(hash.finalize())
}

#[derive(Debug)]
struct Case {
    name: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    status: i32,
    binary: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    observations: Vec<u8>,
}

fn quoted(input: &str) -> Result<(String, usize)> {
    let quote = input.as_bytes().first().copied();
    require(
        matches!(quote, Some(b'\'' | b'"')),
        "unsupported TOML string",
    )?;
    let quote = char::from(quote.expect("validated quote"));
    let triple = input.starts_with(&quote.to_string().repeat(3));
    let mut index = if triple { 3 } else { 1 };
    let mut value = String::new();
    while index < input.len() {
        let character = input[index..].chars().next().expect("nonempty suffix");
        if character == quote {
            let count = input[index..].chars().take_while(|c| *c == quote).count();
            if !triple {
                return Ok((value, index + 1));
            }
            if count >= 3 {
                require(count <= 5, "too many closing TOML quotes")?;
                // TOML permits one or two content quotes next to a triple delimiter.
                value.extend(std::iter::repeat_n(quote, count - 3));
                return Ok((value, index + count));
            }
            value.extend(std::iter::repeat_n(quote, count));
            index += count;
            continue;
        }
        require(
            !character.is_ascii_control() || character == '\t',
            "unsupported control character in TOML string",
        )?;
        index += character.len_utf8();
        if character == '\\' && quote == '"' {
            let escaped = input[index..]
                .chars()
                .next()
                .ok_or_else(|| invalid("unterminated TOML escape"))?;
            value.push(match escaped {
                '"' => '"',
                '\\' => '\\',
                'b' => '\u{8}',
                't' => '\t',
                'n' => '\n',
                'f' => '\u{c}',
                'r' => '\r',
                _ => return Err(invalid("unsupported TOML escape")),
            });
            index += escaped.len_utf8();
        } else {
            value.push(character);
        }
    }
    Err(invalid("unterminated TOML string"))
}

fn scalar(input: &str) -> Result<String> {
    let (value, end) = quoted(input)?;
    require(
        input[end..].trim().is_empty(),
        "unsupported trailing TOML tokens",
    )?;
    Ok(value)
}

fn arguments(input: &str) -> Result<Vec<String>> {
    let mut rest = input
        .strip_prefix('[')
        .ok_or_else(|| invalid("args must be a quoted array"))?
        .trim();
    let mut result = Vec::new();
    loop {
        if let Some(tail) = rest.strip_prefix(']') {
            require(tail.trim().is_empty(), "unsupported tokens after args")?;
            return Ok(result);
        }
        let (value, end) = quoted(rest)?;
        result.push(value);
        rest = rest[end..].trim();
        if let Some(tail) = rest.strip_prefix(',') {
            rest = tail.trim();
        } else {
            require(rest.starts_with(']'), "args require comma separators")?;
        }
    }
}

fn parse_case(name: &str, text: &str, corpus: &BTreeMap<String, Vec<u8>>) -> Result<Case> {
    let mut fields = BTreeMap::new();
    for line in text.lines() {
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| invalid("unsupported TOML line"))?;
        let key = key.trim();
        require(
            fields.insert(key, value.trim()).is_none(),
            format!("duplicate TOML field {key}"),
        )?;
        require(
            matches!(
                key,
                "bin.name"
                    | "args"
                    | "env.add.AGENT"
                    | "env.add.COLUMNS"
                    | "env.add.CRON_FIXTURE"
                    | "status.code"
                    | "fs.sandbox"
                    | "binary"
            ),
            format!("unsupported case field {key}"),
        )?;
    }
    let field = |key: &str| {
        fields
            .get(key)
            .copied()
            .ok_or_else(|| invalid(format!("missing {key}")))
    };
    require(
        scalar(field("bin.name")?)? == "cron-person",
        "unexpected recorded binary",
    )?;
    require(field("fs.sandbox")? == "true", "cases must use a sandbox")?;
    let status = field("status.code")?;
    require(
        !status.is_empty()
            && status
                .bytes()
                .enumerate()
                .all(|(i, b)| b.is_ascii_digit() || (i == 0 && b == b'-')),
        "unsupported exit status",
    )?;
    let status = status
        .parse()
        .map_err(|_| invalid("invalid i32 exit status"))?;
    let mut env = BTreeMap::new();
    for key in ["AGENT", "COLUMNS", "CRON_FIXTURE"] {
        if let Some(value) = fields.get(format!("env.add.{key}").as_str()) {
            env.insert(key.to_owned(), scalar(value)?);
        }
    }
    let binary = match fields.get("binary").copied() {
        None | Some("false") => false,
        Some("true") => true,
        _ => return Err(invalid("binary must be boolean")),
    };
    let side = |suffix: &str| {
        corpus
            .get(&format!("{name}.{suffix}"))
            .cloned()
            .ok_or_else(|| invalid(format!("missing {name}.{suffix}")))
    };
    Ok(Case {
        name: name.to_owned(),
        args: arguments(field("args")?)?,
        env,
        status,
        binary,
        stdout: side("stdout")?,
        stderr: side("stderr")?,
        observations: side("out/observations.json")?,
    })
}

fn load_cases(root: &Path) -> Result<Vec<Case>> {
    let corpus = files(root)?;
    require(
        corpus_digest(&corpus) == CORPUS_SHA,
        "frozen complete corpus identity changed",
    )?;
    let bytes = corpus
        .get("rust-anything.json")
        .ok_or_else(|| invalid("missing corpus config"))?;
    require(
        digest(bytes) == CONFIG_SHA,
        "frozen case configuration changed",
    )?;
    let config: Value = serde_json::from_slice(bytes).map_err(invalid_json)?;
    exact_keys(
        &config,
        &[
            "schema",
            "name",
            "run",
            "normalize",
            "timeout_secs",
            "recorded",
        ],
    )?;
    require(
        config["schema"] == "rust-anything/app-cases@1" && config["name"] == "cron-person",
        "unknown case schema/name",
    )?;
    require(
        config["normalize"] == json!(["timestamps"]) && config["timeout_secs"] == 8,
        "unsupported comparison/timeout settings",
    )?;
    require(
        config["run"]
            == json!([
                "bun",
                "rust/reference/cli-run.mjs",
                "bin/cron-person-go-reference"
            ]),
        "unexpected original recording command",
    )?;
    let names = strings(&config["recorded"])?;
    let unique: BTreeSet<_> = names.iter().cloned().collect();
    require(
        names.len() == CASES && unique.len() == CASES,
        "missing or duplicate frozen names",
    )?;
    let selected: BTreeSet<_> = corpus
        .keys()
        .filter_map(|name| name.strip_suffix(".toml").map(str::to_owned))
        .collect();
    require(selected == unique, "extra or missing TOML case")?;
    require(
        corpus.len() == 1 + 4 * CASES,
        "extra or missing recorded artifact",
    )?;
    names
        .iter()
        .map(|name| {
            let text = std::str::from_utf8(
                corpus
                    .get(&format!("{name}.toml"))
                    .ok_or_else(|| invalid("missing TOML"))?,
            )
            .map_err(|_| invalid("TOML is not UTF-8"))?;
            parse_case(name, text, &corpus).map_err(|e| invalid(format!("{name}: {e}")))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Problem {
    field: String,
    detail: String,
}

fn envelope(case: &Case, problems: &[Problem]) -> Value {
    json!({"case": case.name, "args": case.args,
        "problems": problems.iter().map(|p| json!({"field":p.field,"detail":p.detail})).collect::<Vec<_>>()})
}

struct Approvals {
    expected: BTreeMap<String, Value>,
    used: BTreeSet<String>,
}

impl Approvals {
    fn parse(bytes: &[u8], count: usize) -> Result<Self> {
        let values: Value = serde_json::from_slice(bytes).map_err(invalid_json)?;
        let values = values
            .as_array()
            .ok_or_else(|| invalid("approval policy must be an array"))?;
        require(values.len() == count, "approval count changed")?;
        let mut expected = BTreeMap::new();
        for value in values {
            exact_keys(value, &["case", "args", "problems", "reason"])?;
            let name = value["case"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invalid("approval has no case"))?;
            strings(&value["args"])?;
            let reason = value["reason"]
                .as_str()
                .ok_or_else(|| invalid("approval reason must be text"))?;
            require(!reason.is_empty(), "approval has no reason")?;
            let problems = value["problems"]
                .as_array()
                .ok_or_else(|| invalid("approval problems must be ordered array"))?;
            require(!problems.is_empty(), "empty approval problems")?;
            for problem in problems {
                exact_keys(problem, &["field", "detail"])?;
                require(
                    problem["field"].is_string() && problem["detail"].is_string(),
                    "invalid problem envelope",
                )?;
            }
            let mut value = value.clone();
            value
                .as_object_mut()
                .expect("validated approval object")
                .remove("reason");
            require(
                expected.insert(name.to_owned(), value).is_none(),
                "duplicate approved case",
            )?;
        }
        Ok(Self {
            expected,
            used: BTreeSet::new(),
        })
    }

    fn accept(&mut self, failure: &Value) -> Result<()> {
        let name = failure["case"]
            .as_str()
            .ok_or_else(|| invalid("failure has no case"))?;
        require(
            self.expected.get(name) == Some(failure),
            format!("unapproved full failure envelope: {failure}"),
        )?;
        require(
            self.used.insert(name.to_owned()),
            "duplicate observed failure",
        )
    }

    fn finish(&self) -> Result<()> {
        require(
            self.used.len() == self.expected.len(),
            format!(
                "stale/unobserved approvals: {:?}",
                self.expected
                    .keys()
                    .filter(|key| !self.used.contains(*key))
                    .collect::<Vec<_>>()
            ),
        )
    }
}

fn digits(bytes: &[u8], start: usize, count: usize) -> bool {
    bytes
        .get(start..start + count)
        .is_some_and(|part| part.iter().all(u8::is_ascii_digit))
}

fn fraction(bytes: &[u8], mut end: usize) -> usize {
    if matches!(bytes.get(end), Some(b'.' | b','))
        && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
    {
        end += 2;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
    }
    end
}

fn iso_timestamp(bytes: &[u8]) -> Option<usize> {
    if !(digits(bytes, 0, 4)
        && bytes.get(4) == Some(&b'-')
        && digits(bytes, 5, 2)
        && bytes.get(7) == Some(&b'-')
        && digits(bytes, 8, 2)
        && matches!(bytes.get(10), Some(b'T' | b' '))
        && digits(bytes, 11, 2)
        && bytes.get(13) == Some(&b':')
        && digits(bytes, 14, 2))
    {
        return None;
    }
    let mut end = 16;
    if bytes.get(end) == Some(&b':') && digits(bytes, end + 1, 2) {
        end = fraction(bytes, end + 3);
    }
    if bytes.get(end) == Some(&b'Z') {
        end += 1;
    } else if matches!(bytes.get(end), Some(b'+' | b'-')) && digits(bytes, end + 1, 2) {
        let zone = end + 3;
        let minutes = zone + usize::from(bytes.get(zone) == Some(&b':'));
        if digits(bytes, minutes, 2) {
            end = minutes + 2;
        }
    }
    Some(end)
}

fn boundary(character: Option<char>) -> Result<bool> {
    match character {
        None => Ok(true),
        Some(c) if c.is_ascii() => Ok(!c.is_ascii_alphanumeric() && c != '_'),
        _ => Err(invalid("unsupported Unicode timestamp word boundary")),
    }
}

fn timestamp_length(text: &str, start: usize) -> Result<Option<usize>> {
    let tail = &text[start..];
    let bytes = tail.as_bytes();
    if let Some(end) = iso_timestamp(bytes) {
        return Ok(Some(end));
    }
    let day = bytes.get(..3).is_some_and(|day| {
        [b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat", b"Sun"]
            .iter()
            .any(|candidate| candidate.as_slice() == day)
    });
    let month = bytes.get(4..7).is_some_and(|month| {
        [
            b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov",
            b"Dec",
        ]
        .iter()
        .any(|candidate| candidate.as_slice() == month)
    });
    if day
        && month
        && bytes.get(3) == Some(&b' ')
        && bytes.get(7) == Some(&b' ')
        && digits(bytes, 8, 2)
        && bytes.get(10) == Some(&b' ')
        && digits(bytes, 11, 4)
        && bytes.get(15) == Some(&b' ')
        && digits(bytes, 16, 2)
        && bytes.get(18) == Some(&b':')
        && digits(bytes, 19, 2)
        && bytes.get(21) == Some(&b':')
        && digits(bytes, 22, 2)
        && bytes.get(24..28) == Some(b" GMT")
        && matches!(bytes.get(28), Some(b'+' | b'-'))
        && digits(bytes, 29, 4)
        && boundary(text[..start].chars().next_back())?
    {
        let mut end = 33;
        if tail[end..].starts_with(" (")
            && let Some(close) = tail[end + 2..].find([')', '\n'])
            && tail.as_bytes().get(end + 2 + close) == Some(&b')')
        {
            end += close + 3;
        }
        return Ok(Some(end));
    }
    if digits(bytes, 0, 2)
        && bytes.get(2) == Some(&b':')
        && digits(bytes, 3, 2)
        && bytes.get(5) == Some(&b':')
        && digits(bytes, 6, 2)
    {
        let end = fraction(bytes, 8);
        if boundary(text[..start].chars().next_back())? {
            if boundary(tail[end..].chars().next())? {
                return Ok(Some(end));
            }
            // The optional fractional group can backtrack to the boundary before
            // its punctuation when a following ASCII word prevents a later boundary.
            if end != 8 && boundary(tail[8..].chars().next())? {
                return Ok(Some(8));
            }
        }
    }
    Ok(None)
}

fn normalize(text: &str) -> Result<String> {
    require(
        !text.chars().any(|c| !c.is_ascii() && c.is_numeric()),
        "unsupported non-ASCII numeric timestamp text",
    )?;
    let mut out = String::new();
    let mut at = 0;
    while at < text.len() {
        if let Some(length) = timestamp_length(text, at)? {
            out.push_str("[..]");
            at += length;
        } else {
            let c = text[at..].chars().next().expect("nonempty suffix");
            out.push(c);
            at += c.len_utf8();
        }
    }
    Ok(out)
}

fn lines(text: &str) -> Vec<&str> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

fn line_matches(expected: &str, actual: &str) -> bool {
    if !expected.contains("[..]") {
        return expected == actual;
    }
    let parts: Vec<_> = expected.split("[..]").collect();
    let Some(rest) = actual.strip_prefix(parts[0]) else {
        return false;
    };
    let Some(mut rest) = rest.strip_suffix(parts[parts.len() - 1]) else {
        return false;
    };
    for middle in &parts[1..parts.len() - 1] {
        let Some(index) = rest.find(middle) else {
            return false;
        };
        rest = &rest[index + middle.len()..];
    }
    true
}

fn text_matches(expected: &str, actual: &str) -> bool {
    let (e, a) = (lines(expected), lines(actual));
    let mut next = vec![false; a.len() + 1];
    next[a.len()] = true;
    for line in e.iter().rev() {
        let mut current = vec![false; a.len() + 1];
        for j in (0..=a.len()).rev() {
            current[j] = if *line == "..." {
                next[j] || (j < a.len() && current[j + 1])
            } else {
                j < a.len() && line_matches(line, a[j]) && next[j + 1]
            };
        }
        next = current;
    }
    next[0]
}

#[derive(Clone, Copy)]
enum Op {
    Equal(usize),
    Delete(usize),
    Insert(usize),
}

fn diff_ops(e: &[&str], a: &[&str]) -> Vec<Op> {
    let mut head = 0;
    while head < e.len() && head < a.len() && line_matches(e[head], a[head]) {
        head += 1;
    }
    let mut tail = 0;
    while tail < e.len() - head
        && tail < a.len() - head
        && line_matches(e[e.len() - 1 - tail], a[a.len() - 1 - tail])
    {
        tail += 1;
    }
    let (em, am) = (&e[head..e.len() - tail], &a[head..a.len() - tail]);
    let (n, m) = (em.len(), am.len());
    let mut ops: Vec<_> = (0..head).map(Op::Equal).collect();
    if n.saturating_mul(m) <= 4_000_000 {
        let mut lcs = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i][j] = if line_matches(em[i], am[j]) {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && line_matches(em[i], am[j]) {
                ops.push(Op::Equal(head + j));
                i += 1;
                j += 1;
            } else if i < n && (j == m || lcs[i + 1][j] >= lcs[i][j + 1]) {
                ops.push(Op::Delete(head + i));
                i += 1;
            } else {
                ops.push(Op::Insert(head + j));
                j += 1;
            }
        }
    } else {
        ops.extend((0..n).map(|i| Op::Delete(head + i)));
        ops.extend((0..m).map(|j| Op::Insert(head + j)));
    }
    ops.extend((0..tail).map(|k| Op::Equal(a.len() - tail + k)));
    ops
}

fn render_diff(expected: &str, actual: &str) -> String {
    let (e, a) = (lines(expected), lines(actual));
    let ops = diff_ops(&e, &a);
    let mut out = String::new();
    let mut skipped = false;
    for (k, op) in ops.iter().enumerate() {
        let near = ops[k.saturating_sub(3)..(k + 4).min(ops.len())]
            .iter()
            .any(|op| !matches!(op, Op::Equal(_)));
        match *op {
            Op::Equal(j) if near => {
                skipped = false;
                out += &format!("  {}\n", a[j]);
            }
            Op::Equal(_) => {
                if !skipped {
                    out += "  ⋮\n";
                    skipped = true;
                }
            }
            Op::Delete(i) => {
                skipped = false;
                out += &format!("- {}\n", e[i]);
            }
            Op::Insert(j) => {
                skipped = false;
                out += &format!("+ {}\n", a[j]);
            }
        }
    }
    let trail = |text: &str| text.ends_with('\n') || text.is_empty();
    if out.is_empty() || trail(expected) != trail(actual) {
        out += &format!(
            "(trailing newline: expected {}, got {})\n",
            trail(expected),
            trail(actual)
        );
    }
    out
}

fn compare(expected: &[u8], actual: &[u8], binary: bool) -> Result<Option<String>> {
    if !binary && let (Ok(e), Ok(a)) = (std::str::from_utf8(expected), std::str::from_utf8(actual))
    {
        let (e, a) = (normalize(e)?, normalize(a)?);
        return Ok((!text_matches(&e, &a)).then(|| render_diff(&e, &a)));
    }
    Ok((expected != actual).then(|| {
        format!(
            "binary content differs ({} bytes expected, {} bytes got)\n",
            expected.len(),
            actual.len()
        )
    }))
}

fn problems(
    case: &Case,
    code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
    observations: Option<&[u8]>,
) -> Result<Vec<Problem>> {
    let mut result = Vec::new();
    if code != Some(case.status) {
        result.push(Problem {
            field: "status".into(),
            detail: format!(
                "expected exit code {}, got {}\n",
                case.status,
                code.map_or_else(|| "killed by a signal".into(), |c| format!("exit code {c}"))
            ),
        });
    }
    for (field, expected, actual, binary) in [
        ("stdout", case.stdout.as_slice(), Some(stdout), case.binary),
        ("stderr", case.stderr.as_slice(), Some(stderr), case.binary),
        (
            "file observations.json",
            case.observations.as_slice(),
            observations,
            false,
        ),
    ] {
        let detail = match actual {
            Some(bytes) => compare(expected, bytes, binary)?,
            None => Some("not written\n".into()),
        };
        if let Some(detail) = detail {
            result.push(Problem {
                field: field.into(),
                detail,
            });
        }
    }
    Ok(result)
}

fn exclusive(path: &Path, bytes: &[u8]) -> Result<()> {
    use io::Write as _;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(invalid_json)?;
    bytes.push(b'\n');
    exclusive(path, &bytes)
}

fn redact(bytes: &[u8], work: &Path) -> Result<Vec<u8>> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Ok(bytes.to_vec());
    };
    let canonical = work.canonicalize()?;
    let mut text = text.to_owned();
    for path in [&canonical, work] {
        text = text.replace(
            path.to_str().ok_or_else(|| invalid("non-UTF-8 sandbox"))?,
            "[CWD]",
        );
    }
    Ok(text.into_bytes())
}

#[cfg(unix)]
mod owned {
    use super::*;
    use std::{
        os::unix::process::CommandExt as _,
        process::{Child, Command, ExitStatus, Stdio},
        sync::atomic::{AtomicI32, Ordering},
        thread,
        time::{Duration, Instant},
    };

    pub(super) static CANCELLED: AtomicI32 = AtomicI32::new(0);

    extern "C" fn interrupted(signal: libc::c_int) {
        CANCELLED.store(signal, Ordering::SeqCst);
    }

    pub(super) fn cancellation() -> i32 {
        CANCELLED.load(Ordering::SeqCst)
    }

    pub(super) struct Signals([libc::sighandler_t; 2]);

    impl Signals {
        pub(super) fn install() -> Result<Self> {
            CANCELLED.store(0, Ordering::SeqCst);
            let mut previous = [libc::SIG_DFL; 2];
            for (index, signal) in [libc::SIGTERM, libc::SIGINT].into_iter().enumerate() {
                previous[index] =
                    // SAFETY: this executable installs one process-wide handler before starting
                    // its owned child; the handler only records a process-lifetime atomic.
                    unsafe { libc::signal(signal, interrupted as *const () as libc::sighandler_t) };
                if previous[index] == libc::SIG_ERR {
                    let error = io::Error::last_os_error();
                    if index != 0 {
                        // SAFETY: restore the exact previous disposition returned above.
                        unsafe {
                            libc::signal(libc::SIGTERM, previous[0]);
                        }
                    }
                    return Err(error);
                }
            }
            Ok(Self(previous))
        }
    }

    impl Drop for Signals {
        fn drop(&mut self) {
            for (signal, previous) in [libc::SIGTERM, libc::SIGINT].into_iter().zip(self.0) {
                // SAFETY: restore this executable's saved signal dispositions after its
                // child group has been stopped; no borrowed Rust state enters the handler.
                if unsafe { libc::signal(signal, previous) } == libc::SIG_ERR {
                    eprintln!(
                        "restoring replay signal disposition: {}",
                        io::Error::last_os_error()
                    );
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn group_has_live_members(group: i32) -> Result<bool> {
        let mut members = [0_i32; 1024];
        let capacity = std::mem::size_of_val(&members) as i32;
        let count =
            // SAFETY: libproc writes at most capacity bytes into this initialized PID array.
            // The owned unreaped leader keeps the process-group ID reserved throughout.
            unsafe { libc::proc_listpgrppids(group, members.as_mut_ptr().cast(), capacity) };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Err(invalid("owned replay process-group inventory is empty"));
        }
        // Unlike proc_listpids, this convenience API returns a PID count, not bytes.
        if count as usize >= members.len() {
            return Err(invalid("owned replay process-group inventory is truncated"));
        }
        for pid in members[..count as usize]
            .iter()
            .copied()
            .filter(|pid| *pid > 0)
        {
            // SAFETY: all fields are integers or byte arrays; zero is valid storage.
            let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of_val(&info) as i32;
            // SAFETY: the flavor matches the output struct and its exact writable size.
            // arg=1 includes zombies, which libproc otherwise reports as missing.
            let count = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDT_SHORTBSDINFO,
                    1,
                    (&mut info as *mut libc::proc_bsdshortinfo).cast(),
                    size,
                )
            };
            if count != size {
                let error = io::Error::last_os_error();
                if count <= 0 && error.raw_os_error() == Some(libc::ESRCH) {
                    continue;
                }
                return Err(if count <= 0 {
                    error
                } else {
                    invalid("owned replay process information is truncated")
                });
            }
            if info.pbsi_pgid == group as u32 && info.pbsi_status != libc::SZOMB {
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[cfg(not(target_os = "macos"))]
    fn group_has_live_members(_group: i32) -> Result<bool> {
        // Only Darwin answers EPERM for a group whose members have exited.
        Ok(true)
    }

    /// Sends one signal and reports whether a member received it. Darwin cannot signal
    /// a zombie, nor a member that is exiting but not yet a zombie, and answers EPERM for
    /// both. The first is a finished group; the second becomes one within moments, so
    /// retry until `patience` ends. A lasting EPERM is a real permission failure.
    fn deliver(
        patience: Duration,
        mut send: impl FnMut() -> Result<()>,
        mut has_live_members: impl FnMut() -> Result<bool>,
    ) -> Result<bool> {
        let until = Instant::now() + patience;
        loop {
            let Err(error) = send() else {
                return Ok(true);
            };
            match error.raw_os_error() {
                Some(libc::ESRCH) => return Ok(false),
                Some(libc::EPERM) => {
                    if !has_live_members()? {
                        return Ok(false);
                    }
                    if Instant::now() >= until {
                        return Err(error);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                _ => return Err(error),
            }
        }
    }

    fn signal_group(group: i32, signal: i32) -> Result<bool> {
        let patience = if cfg!(target_os = "macos") {
            Duration::from_secs(1)
        } else {
            Duration::ZERO
        };
        deliver(
            patience,
            || {
                // SAFETY: group is a checked positive ID of the child started with
                // process_group(0). A negative PID targets precisely that owned group,
                // never the caller's group.
                if unsafe { libc::kill(-group, signal) } == 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            },
            || group_has_live_members(group),
        )
    }

    struct Process {
        child: Child,
        group: i32,
        stopped: bool,
    }

    impl Process {
        fn finished(&self) -> Result<bool> {
            // SAFETY: zeroed siginfo is valid storage for waitid's output. WNOWAIT
            // reserves our child's PID until the final group signal has been sent.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: the positive ID is our unreaped child; waitid only writes info.
            let result = unsafe {
                libc::waitid(
                    libc::P_PID,
                    self.group as libc::id_t,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if result != 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: waitid initializes the SIGCHLD payload, including si_pid.
            Ok(unsafe { info.si_pid() } == self.group)
        }

        fn stop(&mut self, grace: Duration) -> Result<ExitStatus> {
            if self.stopped {
                return self.child.wait();
            }
            signal_group(self.group, libc::SIGTERM)?;
            let until = Instant::now() + grace;
            while Instant::now() < until {
                thread::sleep(Duration::from_millis(5));
            }
            // Never reap before this KILL: an exited leader still reserves its ID while
            // redirected descendants may survive. Completed captures need no TERM grace.
            signal_group(self.group, libc::SIGKILL)?;
            let reap = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(status) = self.child.try_wait()? {
                    self.stopped = true;
                    return Ok(status);
                }
                if Instant::now() >= reap {
                    return Err(io::Error::other(
                        "owned replay group shutdown could not be verified; retain evidence",
                    ));
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            if !self.stopped
                && let Err(error) = self.stop(Duration::from_secs(12))
            {
                eprintln!("replay child cleanup: {error}");
            }
        }
    }

    pub(super) fn execute(case: &Case, work: &Path, request: &Path) -> Result<ExitStatus> {
        let root = work
            .parent()
            .ok_or_else(|| invalid("case work has no parent"))?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "fixture_replay_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(work)
            .stdin(Stdio::null())
            .stdout(
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(root.join("driver.stdout"))?,
            )
            .stderr(
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(root.join("driver.stderr"))?,
            )
            .env(REQUEST_ENV, request)
            .env("AGENT", "1")
            .env(
                "CRON_PERSON_GO_REFERENCE",
                root.join("missing-go-reference"),
            )
            .env("RUST_ANYTHING_FALLBACK_LOG", root.join("fallback.log"))
            .process_group(0);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("RUST_ANYTHING_UNIT_") {
                command.env_remove(key);
            }
        }
        command
            .env_remove("CRON_REFERENCE_TRANSPORT")
            .envs(&case.env);
        let child = command.spawn()?;
        let group = i32::try_from(child.id()).map_err(|_| invalid("child process ID overflow"))?;
        let mut process = Process {
            child,
            group,
            stopped: false,
        };
        let result = (|| {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                if cancellation() != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Cargo replay cancelled",
                    ));
                }
                if process.finished()? {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "frozen case exceeded its 8s watchdog",
                    ));
                }
                thread::sleep(Duration::from_millis(2));
            }
        })();
        let cleanup = process.stop(if result.is_ok() {
            Duration::ZERO
        } else {
            Duration::from_secs(12)
        });
        match (result, cleanup) {
            (Ok(()), Ok(status)) if cancellation() == 0 => Ok(status),
            (Ok(()), Ok(_)) => Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "replay cancelled during successful shutdown",
            )),
            (Err(error), Ok(_)) | (Ok(()), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => Err(io::Error::new(
                error.kind(),
                format!("{error}; shutdown: {cleanup}"),
            )),
        }
    }

    #[cfg(test)]
    mod delivery_tests {
        use super::*;

        fn refused() -> Result<()> {
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }

        #[test]
        fn exiting_member_is_awaited_until_it_is_a_zombie() -> Result<()> {
            let mut scans = 0;
            let received = deliver(Duration::from_secs(5), refused, || {
                scans += 1;
                Ok(scans < 3)
            })?;
            assert!(!received);
            assert_eq!(scans, 3);
            Ok(())
        }

        #[test]
        fn lasting_permission_failure_is_reported() {
            let error = deliver(Duration::from_millis(20), refused, || Ok(true))
                .expect_err("a live group that refuses signals is a failure");
            assert_eq!(error.raw_os_error(), Some(libc::EPERM));
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    mod tests {
        use super::*;

        fn shell(script: &str) -> Result<Process> {
            let child = Command::new("/bin/sh")
                .args(["-c", script])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            Ok(Process {
                group: child.id() as i32,
                child,
                stopped: false,
            })
        }

        #[test]
        fn completed_group_is_reaped_after_zombie_inventory() -> Result<()> {
            let mut process = shell("exit 7")?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while !process.finished()? {
                assert!(Instant::now() < deadline, "shell did not finish");
                thread::sleep(Duration::from_millis(2));
            }
            assert!(!group_has_live_members(process.group)?);
            assert!(signal_group(process.group, 0).is_ok());
            assert_eq!(process.stop(Duration::ZERO)?.code(), Some(7));
            assert!(process.stopped);
            Ok(())
        }

        #[test]
        fn live_group_still_receives_termination() -> Result<()> {
            let mut process = shell("exec sleep 30")?;
            assert!(group_has_live_members(process.group)?);
            assert!(signal_group(process.group, 0)?);
            assert!(!process.stop(Duration::ZERO)?.success());
            assert!(process.stopped);
            Ok(())
        }
    }
}

pub fn child(executable: &Path) -> Result<()> {
    let Some(request) = std::env::var_os(REQUEST_ENV) else {
        return Ok(());
    };
    #[cfg(not(unix))]
    {
        let _ = (request, executable);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the frozen CLI replay requires the POSIX fixture protocol",
        ))
    }
    #[cfg(unix)]
    {
        let _signals = owned::Signals::install()?;
        let work = std::env::current_dir()?.canonicalize()?;
        let root = work
            .parent()
            .ok_or_else(|| invalid("owned work has no parent"))?;
        require(
            work.file_name().is_some_and(|name| name == "cwd"),
            "unexpected replay child cwd",
        )?;
        require(
            PathBuf::from(request).canonicalize()? == root.join("request.json"),
            "request must belong to this sandbox",
        )?;
        let request = read_json(&root.join("request.json"))?;
        exact_keys(&request, &["case", "args"])?;
        let args = strings(&request["args"])?;
        let args: Vec<_> = args.into_iter().map(std::ffi::OsString::from).collect();
        let actual = root.join("actual");
        fs::create_dir(&actual)?;
        let result = super::fixture::run_with_capture(
            executable,
            &args,
            &[],
            &owned::CANCELLED,
            Some(&actual),
        );
        let interrupted = owned::cancellation();
        match result {
            Ok(output) => {
                exclusive(&actual.join("stdout"), &output.stdout)?;
                exclusive(&actual.join("stderr"), &output.stderr)?;
                write_json(
                    &actual.join("status.json"),
                    &json!({"code": output.status.code(), "interrupted": interrupted}),
                )?;
                require(
                    interrupted == 0,
                    format!("fixture interrupted by signal {interrupted}"),
                )
            }
            Err(error) => {
                exclusive(&actual.join("stdout"), &error.stdout)?;
                exclusive(&actual.join("stderr"), &error.stderr)?;
                write_json(
                    &actual.join("status.json"),
                    &json!({"error": error.to_string(), "interrupted": interrupted}),
                )?;
                Err(io::Error::other(error))
            }
        }
    }
}

#[cfg(unix)]
fn execute_case(case: &Case, root: &Path) -> Result<Vec<Problem>> {
    fs::create_dir(root)?;
    let work = root.join("cwd");
    fs::create_dir(&work)?;
    let request = root.join("request.json");
    write_json(&request, &json!({"case": case.name, "args": case.args}))?;
    let result = owned::execute(case, &work, &request);
    match &result {
        Ok(status) => write_json(
            &root.join("driver-result.json"),
            &json!({"success":status.success(),"code":status.code()}),
        )?,
        Err(error) => write_json(
            &root.join("driver-result.json"),
            &json!({"error":error.to_string(),"kind":format!("{:?}",error.kind()),"signal":owned::cancellation()}),
        )?,
    }
    require(
        result?.success(),
        format!("fixture driver failed; raw evidence: {}", root.display()),
    )?;
    let status = read_json(&root.join("actual/status.json"))?;
    exact_keys(&status, &["code", "interrupted"])?;
    require(
        status["interrupted"] == 0,
        "interrupted case cannot be accepted",
    )?;
    let code = if status["code"].is_null() {
        None
    } else {
        Some(
            i32::try_from(
                status["code"]
                    .as_i64()
                    .ok_or_else(|| invalid("invalid actual exit code"))?,
            )
            .map_err(|_| invalid("actual exit code overflow"))?,
        )
    };
    let stdout = redact(&fs::read(root.join("actual/stdout"))?, &work)?;
    let stderr = redact(&fs::read(root.join("actual/stderr"))?, &work)?;
    let observation_path = work.join("observations.json");
    let observations = match fs::read(&observation_path) {
        Ok(bytes) => Some(redact(&bytes, &work)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let fallback = root.join("fallback.log");
    match fs::read(&fallback) {
        Ok(bytes) => require(
            bytes.is_empty(),
            "native candidate executed an original fallback",
        )?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    require(
        !root.join("missing-go-reference").try_exists()?,
        "missing reference guard unexpectedly exists",
    )?;
    problems(case, code, &stdout, &stderr, observations.as_deref())
}

pub fn run(executable: &Path) -> Result<()> {
    #[cfg(not(unix))]
    {
        let _ = executable;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the frozen CLI corpus requires POSIX shell and file modes; it has no Windows acceptance claim",
        ))
    }
    #[cfg(unix)]
    {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
        let corpus = app
            .parent()
            .ok_or_else(|| invalid("app has no parent"))?
            .join("app-cases");
        let cases = load_cases(&corpus)?;
        let policy = fs::read(app.join("replay/known-diffs.json"))?;
        require(
            digest(&policy) == POLICY_SHA,
            "approval bytes differ from the approved source policy",
        )?;
        let mut approvals = Approvals::parse(&policy, APPROVED)?;
        let names: BTreeSet<_> = cases.iter().map(|case| case.name.as_str()).collect();
        require(
            approvals
                .expected
                .keys()
                .all(|name| names.contains(name.as_str())),
            "approval names an unknown case",
        )?;
        let executable = executable.canonicalize()?;
        require(executable.is_file(), "Cargo binary is missing")?;
        let before = digest(&fs::read(&executable)?);
        // The missing-configuration cases must not discover an ancestor checkout's .cronrc.
        // Only complete acceptance removes the owned fixture and its diagnostic output.
        let evidence = tempfile::Builder::new()
            .prefix("cargo-cli-replay-")
            .tempdir()?
            .keep();
        let retain_error = |error: io::Error| {
            io::Error::new(
                error.kind(),
                format!("{error}; retained {}", evidence.display()),
            )
        };
        let _signals = owned::Signals::install().map_err(retain_error)?;
        let mut failures = Vec::new();
        let mut passed = 0;
        let result = (|| {
            for case in &cases {
                if owned::cancellation() != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "replay cancelled",
                    ));
                }
                let actual = execute_case(case, &evidence.join(&case.name))?;
                if actual.is_empty() {
                    passed += 1;
                } else {
                    let failure = envelope(case, &actual);
                    // Preserve unexpected envelopes as well; their presence still fails below.
                    failures.push(failure);
                }
            }
            require(
                owned::cancellation() == 0,
                "replay cancelled before acceptance",
            )?;
            require(
                digest(&fs::read(&executable)?) == before,
                "executed Cargo binary changed during replay",
            )?;
            require(
                corpus_digest(&files(&corpus)?) == CORPUS_SHA,
                "recorded corpus changed during replay",
            )?;
            require(
                digest(&fs::read(app.join("replay/known-diffs.json"))?) == POLICY_SHA,
                "approval policy changed during replay",
            )?;
            for failure in &failures {
                approvals.accept(failure)?;
            }
            approvals.finish()?;
            require(
                passed + approvals.used.len() == CASES && approvals.used.len() == APPROVED,
                "incomplete CLI acceptance",
            )
        })();
        let cancelled = owned::cancellation();
        let accepted = result.is_ok() && cancelled == 0;
        let observed = passed + failures.len();
        let report = json!({"schema":"cron-person/cargo-replay@1","total":CASES,"observed":observed,"passed":passed,
            "approved":approvals.used.len(),"skipped":0,"failures":failures,"accepted":accepted,
            "incomplete":!accepted,"interrupted":cancelled,
            "corpus_sha256":CORPUS_SHA,"config_sha256":CONFIG_SHA,"policy_sha256":POLICY_SHA,
            "executable":executable,"executable_sha256":before,"evidence":evidence,
            "error":result.as_ref().err().map(ToString::to_string)});
        write_json(&evidence.join("report.json"), &report).map_err(retain_error)?;
        match result {
            Ok(()) if owned::cancellation() == 0 => {
                fs::remove_dir_all(&evidence).map_err(retain_error)?;
                if owned::cancellation() != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "cancelled during completed replay evidence cleanup",
                    ));
                }
                println!(
                    "CLI replay: {passed} exact passes + {APPROVED} exact approved envelopes = {CASES}; no skipped cases"
                );
                Ok(())
            }
            Ok(()) => Err(io::Error::new(
                io::ErrorKind::Interrupted,
                format!(
                    "cancelled after comparison; retained {}",
                    evidence.display()
                ),
            )),
            Err(error) => Err(io::Error::new(
                error.kind(),
                format!("{error}; retained {}", evidence.display()),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("app-cases")
    }

    fn sample_case() -> Case {
        Case {
            name: "example".into(),
            args: vec!["status".into()],
            env: BTreeMap::new(),
            status: 0,
            binary: false,
            stdout: b"old\n".to_vec(),
            stderr: Vec::new(),
            observations: b"{}\n".to_vec(),
        }
    }

    fn synthetic_policy() -> Value {
        json!([{"case":"example","args":["status"],"problems":[
            {"field":"stdout","detail":"- old\n+ new\n"},
            {"field":"stderr","detail":"+ warning\n"}
        ],"reason":"specific reviewed diagnostics"}])
    }

    fn policy(bytes: &Value) -> Approvals {
        Approvals::parse(&serde_json::to_vec(bytes).unwrap(), 1).unwrap()
    }

    fn failure(value: &Value) -> Value {
        let mut result = value[0].clone();
        result.as_object_mut().unwrap().remove("reason");
        result
    }

    #[test]
    fn frozen_loader_preserves_every_original_case_and_artifact() {
        let cases = load_cases(&corpus_root()).unwrap();
        assert_eq!(cases.len(), CASES);
        assert_eq!(cases.iter().filter(|case| case.status == 0).count(), 419);
        assert_eq!(cases.iter().filter(|case| case.status == 1).count(), 135);
        assert_eq!(cases.iter().filter(|case| case.status == 7).count(), 2);
        assert_eq!(cases.iter().filter(|case| case.binary).count(), 4);
        for case in cases.iter().filter(|case| case.binary) {
            assert!(
                case.args
                    .iter()
                    .any(|arg| arg == r"printf '\377\000\376'; printf '\375' >&2")
            );
        }
        let inputs = files(&corpus_root()).unwrap();
        assert_eq!(inputs.len(), 2225);
        assert_eq!(corpus_digest(&inputs), CORPUS_SHA);
        assert_eq!(
            cases
                .iter()
                .map(|case| &case.name)
                .collect::<BTreeSet<_>>()
                .len(),
            CASES
        );
    }

    #[test]
    fn bounded_toml_preserves_shell_and_quoted_arguments() {
        assert_eq!(
            arguments(r#"["task", "run", "space and \"quote\"", 'literal\\value',]"#).unwrap(),
            ["task", "run", "space and \"quote\"", r"literal\\value"]
        );
        assert_eq!(
            arguments(r#"["exec", "sh", "-c", '''printf '\377\000\376'; printf '\375' >&2''']"#)
                .unwrap()[3],
            r"printf '\377\000\376'; printf '\375' >&2"
        );
        assert_eq!(scalar(r#""a\nb\t\\c""#).unwrap(), "a\nb\t\\c");
        for unsupported in [
            r#"[7]"#,
            r#"["a" "b"]"#,
            r#"["a"] # comment"#,
            r#"["\u0041"]"#,
            r#"["a\/b"]"#,
            "['''one\ntwo''']",
            "['literal\u{7f}']",
            "[true]",
            "[] extra",
        ] {
            assert!(arguments(unsupported).is_err(), "accepted {unsupported}");
        }
    }

    #[test]
    fn triple_basic_preserves_the_recorded_execution_argument() {
        let args = arguments(r#"["exec", ".", """printf '%s' "$GREETING""""]"#).unwrap();
        assert_eq!(args, ["exec", ".", r#"printf '%s' "$GREETING""#]);
        let corpus = files(&corpus_root()).unwrap();
        for (name, agent) in [
            ("execution-281-agent-0", "0"),
            ("execution-380-agent-1", "1"),
        ] {
            let text = std::str::from_utf8(&corpus[&format!("{name}.toml")]).unwrap();
            let case = parse_case(name, text, &corpus).unwrap();
            assert_eq!(case.args, args);
            assert_eq!(case.env["AGENT"], agent);
        }
    }

    #[test]
    fn triple_delimiters_preserve_content_quotes_and_array_boundaries() {
        for quote in ["\"", "'"] {
            let delimiter = quote.repeat(3);
            for leading in 0..=2 {
                for trailing in 0..=2 {
                    let value =
                        format!("{}middle{}", quote.repeat(leading), quote.repeat(trailing));
                    let encoded = format!("{delimiter}{value}{delimiter}");
                    assert_eq!(scalar(&encoded).unwrap(), value);
                    assert_eq!(
                        arguments(&format!("[{encoded}, \"next\"]")).unwrap(),
                        [value, "next".into()]
                    );
                }
            }
        }
        let basic = format!("{}a\\nb\\t\\\\c\\\"quoted\\\"{}", "\"\"\"", "\"\"\"");
        assert_eq!(scalar(&basic).unwrap(), "a\nb\t\\c\"quoted\"");
        assert_eq!(scalar("'''a\\nb\\t\\c'''").unwrap(), r"a\nb\t\c");
        for invalid in [
            "\"\"\"unfinished",
            "'''unfinished",
            "\"\"\"a\nline\"\"\"",
            "\"\"\"bad\\u0041\"\"\"",
            "\"\"\"x\"\"\"\"\"\"",
        ] {
            assert!(scalar(invalid).is_err(), "accepted {invalid}");
        }
    }

    #[test]
    fn case_loader_rejects_unknown_duplicate_or_skipped_fields() {
        let base =
            "bin.name = \"cron-person\"\nargs = [\"status\"]\nstatus.code = 0\nfs.sandbox = true\n";
        let sidecars = BTreeMap::from([
            ("example.stdout".into(), Vec::new()),
            ("example.stderr".into(), Vec::new()),
            ("example.out/observations.json".into(), b"{}\n".to_vec()),
        ]);
        assert_eq!(
            parse_case("example", base, &sidecars).unwrap().args,
            ["status"]
        );
        for extra in [
            "status = \"skipped\"\n",
            "status.code = 0\n",
            "stdin = \"x\"\n",
            "fs.base = \"fixture\"\n",
            "env.remove = [\"AGENT\"]\n",
            "unknown = true\n",
        ] {
            assert!(
                parse_case("example", &format!("{base}{extra}"), &sidecars).is_err(),
                "accepted {extra}"
            );
        }
        assert!(
            parse_case(
                "example",
                &base.replace("status.code = 0", "status.code = 0.0"),
                &sidecars
            )
            .is_err()
        );
        assert!(
            parse_case(
                "example",
                &base.replace("fs.sandbox = true", "fs.sandbox = false"),
                &sidecars
            )
            .is_err()
        );
        assert!(parse_case("example", base, &BTreeMap::new()).is_err());
    }

    #[test]
    fn corpus_identity_binds_path_content_and_additions() {
        let original = BTreeMap::from([("a".into(), b"bc".to_vec())]);
        let changed_path = BTreeMap::from([("ab".into(), b"c".to_vec())]);
        let changed_bytes = BTreeMap::from([("a".into(), b"bd".to_vec())]);
        let mut added = original.clone();
        added.insert("extra".into(), Vec::new());
        for changed in [&changed_path, &changed_bytes, &added] {
            assert_ne!(corpus_digest(&original), corpus_digest(changed));
        }
    }

    #[test]
    fn timestamps_follow_source_ascii_grammar_and_backtracking() {
        let text = "2026-11-30T12:34Z 2026-11-30 12:34:56,789+0130 Mon Nov 30 2026 12:34:56 GMT+0100 (Local Zone) 12:34:56.123";
        assert_eq!(normalize(text).unwrap(), "[..] [..] [..] [..]");
        assert_eq!(
            normalize("word12:34:56 12:34:56word 12:34:56.123word").unwrap(),
            "word12:34:56 12:34:56word [..].123word"
        );
        assert_eq!(normalize("x2026-11-30T12:34:56Zy").unwrap(), "x[..]y");
        assert_eq!(normalize("12:34:56,12!").unwrap(), "[..]!");
        assert!(normalize("١٢:٣٤:٥٦").is_err());
        assert!(normalize("é12:34:56").is_err());
        assert!(normalize("12:34:56é").is_err());
        assert_eq!(normalize("plain café").unwrap(), "plain café");
    }

    #[test]
    fn text_wildcards_lines_and_binary_comparison_preserve_source_rules() {
        assert!(text_matches(
            "head [..] tail\n...\nend\n",
            "head variable tail\nother\nlines\nend"
        ));
        assert!(text_matches("...", ""));
        assert!(text_matches("a\r\nb\n", "a\nb"));
        assert!(text_matches("", "\n"));
        assert!(!text_matches("a[..]b[..]c", "acb"));
        assert!(!text_matches("start\nend", "start\nextra\nend"));
        assert_eq!(
            compare(b"at 10:20:30\n", b"at 11:22:33", false).unwrap(),
            None
        );
        assert!(compare(b"[..]", b"native", true).unwrap().is_some());
        assert!(compare(b"x\n", b"x", true).unwrap().is_some());
        assert_eq!(compare(b"\xff\0", b"\xff\0", false).unwrap(), None);
        assert_eq!(
            compare(b"\xff", b"\xfe", false).unwrap().unwrap(),
            "binary content differs (1 bytes expected, 1 bytes got)\n"
        );
    }

    #[test]
    fn renderer_preserves_context_order_ties_and_trailing_newlines() {
        assert_eq!(render_diff("old\n", "new\n"), "- old\n+ new\n");
        assert_eq!(render_diff("a\nb\n", "b\na\n"), "- a\n  b\n+ a\n");
        assert_eq!(
            render_diff("x\n", "x"),
            "  ⋮\n(trailing newline: expected true, got false)\n"
        );
        assert_eq!(
            render_diff("", ""),
            "(trailing newline: expected true, got true)\n"
        );
        assert_eq!(
            render_diff(
                "0\n1\n2\n3\n4\n5\n6\n7\nold\n",
                "0\n1\n2\n3\n4\n5\n6\n7\nnew\n"
            ),
            "  ⋮\n  5\n  6\n  7\n- old\n+ new\n"
        );
    }

    #[test]
    fn problems_keep_status_streams_files_and_full_order() {
        let mut case = sample_case();
        case.binary = true;
        case.observations = b"at 10:20:30\n".to_vec();
        let actual = problems(&case, Some(7), b"new\n", b"warning\n", None).unwrap();
        assert_eq!(
            actual.iter().map(|p| p.field.as_str()).collect::<Vec<_>>(),
            ["status", "stdout", "stderr", "file observations.json"]
        );
        assert_eq!(actual[0].detail, "expected exit code 0, got exit code 7\n");
        assert_eq!(actual[3].detail, "not written\n");
        assert!(
            problems(
                &case,
                Some(0),
                &case.stdout,
                &case.stderr,
                Some(b"at 11:22:33\n")
            )
            .unwrap()
            .is_empty()
        );
        assert_eq!(
            problems(
                &case,
                None,
                &case.stdout,
                &case.stderr,
                Some(&case.observations)
            )
            .unwrap()[0]
                .detail,
            "expected exit code 0, got killed by a signal\n"
        );
    }

    #[test]
    fn approvals_require_exact_argv_ordered_problems_and_every_byte() {
        let source = synthetic_policy();
        let original = failure(&source);
        let mut variants = Vec::new();
        let mut changed = original.clone();
        changed["args"] = json!(["status", "--json"]);
        variants.push(changed);
        let mut changed = original.clone();
        changed["case"] = json!("unknown");
        variants.push(changed);
        let mut changed = original.clone();
        changed["problems"][0]["detail"] = json!("- old\n+ newer\n");
        variants.push(changed);
        let mut changed = original.clone();
        changed["problems"].as_array_mut().unwrap().reverse();
        variants.push(changed);
        let mut changed = original.clone();
        changed["problems"].as_array_mut().unwrap().pop();
        variants.push(changed);
        let mut changed = original.clone();
        changed["problems"]
            .as_array_mut()
            .unwrap()
            .push(json!({"field":"status","detail":"extra"}));
        variants.push(changed);
        let mut changed = original.clone();
        changed["extra"] = json!(true);
        variants.push(changed);
        for changed in variants {
            assert!(
                policy(&source).accept(&changed).is_err(),
                "accepted {changed}"
            );
        }
        let mut approved = policy(&source);
        assert!(approved.finish().is_err());
        approved.accept(&original).unwrap();
        assert!(approved.accept(&original).is_err());
        approved.finish().unwrap();
        let mut duplicate = source.clone();
        duplicate.as_array_mut().unwrap().push(source[0].clone());
        assert!(Approvals::parse(&serde_json::to_vec(&duplicate).unwrap(), 2).is_err());
        let mut unknown = source.clone();
        unknown[0]["normalize"] = json!("anything");
        assert!(Approvals::parse(&serde_json::to_vec(&unknown).unwrap(), 1).is_err());
    }

    #[test]
    fn actual_eighteen_diagnostics_have_exact_source_derived_envelopes() {
        let cases = load_cases(&corpus_root()).unwrap();
        let bytes = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("replay/known-diffs.json"))
            .unwrap();
        assert_eq!(digest(&bytes), POLICY_SHA);
        let mut approvals = Approvals::parse(&bytes, APPROVED).unwrap();
        let names: Vec<_> = approvals.expected.keys().cloned().collect();
        for name in names {
            let case = cases.iter().find(|case| case.name == name).unwrap();
            let original = std::str::from_utf8(&case.stderr).unwrap();
            let go = "invalid character 'o' in literal null (expecting 'u')";
            assert_eq!(original.matches(go).count(), 1);
            let diagnostic = original.replace(go, "expected ident at line 1 column 2");
            let actual = problems(
                case,
                Some(case.status),
                &case.stdout,
                diagnostic.as_bytes(),
                Some(&case.observations),
            )
            .unwrap();
            assert_eq!(actual.len(), 1);
            assert_eq!(actual[0].field, "stderr");
            approvals.accept(&envelope(case, &actual)).unwrap();
        }
        approvals.finish().unwrap();
        assert_eq!(approvals.used.len(), APPROVED);
    }
}
