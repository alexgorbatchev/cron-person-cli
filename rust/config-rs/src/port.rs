//! Configuration defaults, loading and limits, with a lossless reference boundary.
#![forbid(unsafe_code)]

#[path = "config.rs"]
mod config;
#[path = "error.rs"]
mod error;
#[path = "json.rs"]
pub mod json;
pub use config::{Config, History, default_path, default_path_os, load, parse};
pub use error::Error;

use base64::{
    Engine, alphabet,
    engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig},
};
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
);

fn result(config: Config) -> String {
    let output = config.history.max_output_bytes();
    let (age, size) = config.history.retention();
    // INFALLIBLE: concrete struct contains only string field names and integer values,
    // matching the original adapter's checked, infallible JSON marshaling.
    let config = serde_json::to_string(&config).expect("integer configuration JSON");
    // The reference result is itself a JSON string: retain its fixed field order.
    format!(r#"{{"config":{config},"output":{output},"age":{age},"size":{size}}}"#)
}

/// Return production defaults and the limits derived from them.
pub fn defaults() -> Result<String, String> {
    Ok(result(Config::default()))
}

fn fixture_error(error: std::io::Error) -> String {
    error.to_string()
}

/// Exercise the same real file scenarios as the Go reference adapter.
pub fn load_case(data: String, kind: String) -> Result<String, String> {
    let data: Vec<u8> = data
        .bytes()
        .filter(|byte| !matches!(byte, b'\r' | b'\n'))
        .collect();
    let data = BASE64
        .decode(data)
        .map_err(|_| "invalid data base64".to_string())?;
    let dir = tempfile::Builder::new()
        .prefix("cron-person-config-rust-")
        .tempdir()
        .map_err(fixture_error)?;
    let mut path = dir.path().join("config.json");
    match kind.as_str() {
        "file" => std::fs::write(&path, data).map_err(fixture_error)?,
        "directory" => std::fs::create_dir(&path).map_err(fixture_error)?,
        "missing" => (),
        "parent-file" => {
            std::fs::write(&path, []).map_err(fixture_error)?;
            path = path.join("config.json");
        }
        _ => return Err("invalid file kind".into()),
    }
    let loaded = load(&path).map_err(|error| {
        error
            .to_string()
            .replace(path.to_string_lossy().as_ref(), "CONFIG")
    });
    let cleanup = dir.close().map_err(fixture_error);
    loaded.and_then(|config| cleanup.map(|()| result(config)))
}

/// Explicit inputs keep the bridge independent of process-global environment mutation.
pub fn default_path_case(xdg: String, home: String, present: bool) -> Result<String, String> {
    default_path(&xdg, present.then_some(home.as_str()))
}
