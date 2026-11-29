use super::error::Error;
use super::json;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    ffi::OsStr,
    fs::OpenOptions,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Config {
    pub history: History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct History {
    pub retention_days: i64,
    pub max_size_mb: i64,
    pub max_run_mb: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            history: History {
                retention_days: 30,
                max_size_mb: 100,
                max_run_mb: 10,
            },
        }
    }
}

impl History {
    pub fn max_output_bytes(&self) -> i64 {
        self.max_run_mb.wrapping_shl(20)
    }
    pub fn retention(&self) -> (i64, i64) {
        (
            self.retention_days.wrapping_mul(86_400_000_000_000),
            self.max_size_mb.wrapping_shl(20),
        )
    }
}

fn clean(path: &Path) -> PathBuf {
    let bytes = display_rs::port::clean_path(path.as_os_str().as_encoded_bytes(), cfg!(windows));
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(bytes).into()
    }
    #[cfg(windows)]
    {
        String::from_utf8_lossy(&bytes).into_owned().into()
    }
}

pub fn default_path(xdg: &str, home: Option<&str>) -> Result<String, String> {
    default_path_os(OsStr::new(xdg), home.map(OsStr::new))
        .map(|path| path.to_string_lossy().into_owned())
}

/// Resolve native environment values without replacing Unix path bytes.
pub fn default_path_os(xdg: &OsStr, home: Option<&OsStr>) -> Result<PathBuf, String> {
    let (home_key, missing) = if cfg!(windows) {
        ("USERPROFILE", "%userprofile%")
    } else {
        ("HOME", "$HOME")
    };
    for (key, value) in [("XDG_CONFIG_HOME", Some(xdg)), (home_key, home)] {
        if value.is_some_and(|value| value.as_encoded_bytes().contains(&0)) {
            return Err(format!("invalid environment {key}"));
        }
    }
    let base = if Path::new(xdg).is_absolute() {
        PathBuf::from(xdg)
    } else {
        let home = home
            .filter(|home| !home.is_empty())
            .ok_or_else(|| format!("resolving user home directory: {missing} is not defined"))?;
        if cfg!(windows) && home.as_encoded_bytes().ends_with(b":") {
            let mut base = home.to_owned();
            base.push(".config");
            base.into()
        } else {
            Path::new(home).join(".config")
        }
    };
    Ok(clean(&base.join("cron-person").join("config.json")))
}

pub fn load(path: &Path) -> Result<Config, Error> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x02000000).share_mode(3); // FILE_FLAG_BACKUP_SEMANTICS
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(Error::reading(path, "open", error)),
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| Error::reading(path, "read", error))?;
    parse(&bytes, path)
}

fn unmarshal_error(value: &str, target: &str) -> String {
    let actual = match value.as_bytes()[0] {
        b'{' => "object".into(),
        b'[' => "array".into(),
        b'"' => "string".into(),
        b't' | b'f' => "bool".into(),
        _ if target.ends_with(" int") => format!("number {value}"),
        _ => "number".into(),
    };
    format!("json: cannot unmarshal {actual} into Go {target}")
}

// Go's foldName uses Unicode simple folding; the only non-ASCII folds to letters in these tags
// are long-s (S) and Kelvin sign (K). Preserve them without widening to full case folding.
fn fold(key: &str) -> String {
    key.chars()
        .map(|ch| match ch {
            '\u{017f}' => 's',
            '\u{212a}' => 'k',
            _ => ch.to_ascii_lowercase(),
        })
        .collect()
}

fn decode(value: &str, history: &mut History, nested: bool) -> Result<(), String> {
    if value == "null" {
        return Ok(());
    }
    if !value.starts_with('{') {
        let target = if nested {
            "struct field Config.history of type config.History"
        } else {
            "value of type config.Config"
        };
        return Err(unmarshal_error(value, target));
    }
    // Syntax and depth are validated before decoding. No partial config escapes
    // on error, so later mutations cannot change the first reported failure.
    // Keep duplicates and order, borrowing raw values rather than copying nested objects.
    let fields: Vec<(String, &RawValue)> =
        tuple_vec_map::deserialize(&mut serde_json::Deserializer::from_str(value))
            .map_err(|error| error.to_string())?;
    for (key, value) in fields {
        let name = fold(&key);
        let value = value.get();
        let field = match (nested, name.as_str()) {
            (true, "retention_days") => Some(&mut history.retention_days),
            (true, "max_size_mb") => Some(&mut history.max_size_mb),
            (true, "max_run_mb") => Some(&mut history.max_run_mb),
            _ => None,
        };
        if let Some(target) = field {
            if value != "null" {
                *target = value.parse::<i64>().map_err(|_| {
                    unmarshal_error(
                        value,
                        &format!("struct field History.history.{name} of type int"),
                    )
                })?;
            }
        } else if !nested && name == "history" {
            decode(value, history, true)?;
        } else {
            return Err(format!("json: unknown field {}", json::quote(&key, '"')));
        }
    }
    Ok(())
}

pub fn parse(bytes: &[u8], path: impl AsRef<Path>) -> Result<Config, Error> {
    let path = path.as_ref();
    let parsing = |detail| Error::message("parsing", path, detail);
    let (text, offsets) = json::text(bytes);
    let mut decoder = serde_json::Deserializer::from_str(&text);
    // Decode one value without StreamDeserializer's extra scalar-boundary check.
    // Go's Decoder accepts the first value even when another token immediately follows it.
    let value = <&RawValue>::deserialize(&mut decoder).map_err(|error| {
        parsing(json::syntax(
            &error,
            &text,
            bytes,
            &offsets,
            "config.Config",
        ))
    })?;
    let value = value.get();
    json::structure(value.as_bytes()).map_err(parsing)?;
    let consumed = text.bytes().take_while(|byte| json::space(*byte)).count() + value.len();
    let mut config = Config::default();
    decode(value, &mut config.history, false).map_err(parsing)?;
    if !text[consumed..].bytes().all(json::space) {
        return Err(parsing(
            "unexpected data after the configuration object".into(),
        ));
    }
    if config.history.retention_days < 0
        || config.history.max_size_mb < 0
        || config.history.max_run_mb < 0
    {
        return Err(Error::message("invalid", path,
            "history.retention_days, history.max_size_mb, and history.max_run_mb must be zero or greater".into()));
    }
    Ok(config)
}
