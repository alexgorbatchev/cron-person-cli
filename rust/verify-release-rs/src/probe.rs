//! Test-only transport. Each operation calls the real library boundary.
use base64::Engine;
use cron_person_verify_release::{
    archive, compat, native,
    verifier::{self, Asset, Config, Verifier},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    op: String,
    text: String,
    data: Option<String>,
    version: String,
    os: String,
    arch: String,
    name: String,
    binary: String,
    path: String,
    api: String,
    token: String,
    args: Vec<String>,
    raw_text: Option<String>,
    raw_path: Option<String>,
    config: ReferenceConfig,
    assets: Vec<Asset>,
    code: i32,
    fixture_address: String,
    fixture_production: bool,
    timeout_ms: u64,
    raw_token: Option<String>,
}

// Go's test transport marshals exported struct field names. Keep that schema
// separate from production YAML tags so fixtures cannot widen accepted config.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ReferenceConfig {
    project_name: String,
    builds: Vec<ReferenceBuild>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ReferenceBuild {
    binary: String,
    goos: Option<Vec<String>>,
    goarch: Option<Vec<String>>,
}

impl ReferenceConfig {
    fn native(&self) -> Config {
        Config {
            project_name: self.project_name.clone().into(),
            builds: self
                .builds
                .iter()
                .map(|build| verifier::Build {
                    binary: build.binary.clone().into(),
                    goos: build
                        .goos
                        .as_ref()
                        .map(|values| values.iter().cloned().map(Into::into).collect()),
                    goarch: build
                        .goarch
                        .as_ref()
                        .map(|values| values.iter().cloned().map(Into::into).collect()),
                })
                .collect(),
        }
    }
}

fn fixture_client(
    input: &Input,
) -> Result<cron_person_verify_release::transport::Client, compat::Diagnostic> {
    let address = if input.fixture_address.is_empty() {
        None
    } else {
        Some(
            input
                .fixture_address
                .parse()
                .map_err(|error: std::net::AddrParseError| error.to_string())?,
        )
    };
    let timeout = if input.timeout_ms == 0 {
        std::time::Duration::from_secs(5)
    } else {
        std::time::Duration::from_millis(input.timeout_ms)
    };
    if input.fixture_production {
        cron_person_verify_release::transport::Client::fixture_production(address, timeout)
    } else {
        cron_person_verify_release::transport::Client::fixture(address, timeout)
    }
}

fn observe(input: Input) -> Result<Value, cron_person_verify_release::compat::Diagnostic> {
    let scratch = tempfile::Builder::new()
        .prefix("verify-release-characterization-")
        .tempdir()
        .map_err(|error| error.to_string())?;
    let mut path = scratch.path().join("input");
    let mut stdout = Vec::new();
    let mut value = Value::Null;
    let data = base64::engine::general_purpose::STANDARD
        .decode(input.data.as_deref().unwrap_or_default())
        .map_err(|error| error.to_string())?;
    let decode = |text: Option<&str>| {
        base64::engine::general_purpose::STANDARD
            .decode(text.unwrap_or_default())
            .map_err(|error| error.to_string())
    };
    let raw_text = decode(input.raw_text.as_deref())?;
    let raw_path = decode(input.raw_path.as_deref())?;
    let token = input
        .raw_token
        .as_deref()
        .map(|raw| decode(Some(raw)))
        .transpose()?
        .unwrap_or_else(|| input.token.as_bytes().to_vec());
    let write = |path: &Path, data: &[u8]| {
        std::fs::write(path, data).map_err(|error| compat::path_error("open", path, &error))
    };
    let result: Result<(), compat::Diagnostic> = match input.op.as_str() {
        "http-read" => {
            let mut checker = Verifier::production(&mut stdout)?;
            checker.client = fixture_client(&input)?;
            checker.token = token;
            match checker.fixture_get(&input.api) {
                Err(error) => Err(error),
                Ok(mut response) => {
                    let mut bytes = Vec::new();
                    let result = response
                        .read_to_end(&mut bytes)
                        .map_err(|e| compat::io_text(&e));
                    value = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
                    result.map(|_| ())
                }
            }
        }
        "errno" => Err(compat::io_text(&std::io::Error::from_raw_os_error(
            input.code,
        ))),
        "module-raw" => cron_person_verify_release::buildinfo::parse_module_bytes(&raw_text)
            .map_err(Into::into)
            .map(|settings| {
                let settings: std::collections::HashMap<_, _> = settings
                    .into_iter()
                    .map(|(key, value)| {
                        (
                            base64::engine::general_purpose::STANDARD.encode(key),
                            base64::engine::general_purpose::STANDARD.encode(value),
                        )
                    })
                    .collect();
                value = json!(settings);
            }),
        "binary-raw" => {
            path = scratch.path().join(compat::os_string(&raw_path));
            write(&path, &data)
                .and_then(|()| native::check_binary(&path, &input.version, &input.os, &input.arch))
        }
        "path-raw" => native::check_binary(
            &scratch.path().join(compat::os_string(&raw_path)),
            &input.version,
            &input.os,
            &input.arch,
        ),
        "workflow-raw" => {
            let mut checker = Verifier::production(&mut stdout)?;
            checker.client = fixture_client(&input)?;
            checker.api = input.api;
            checker.token = token;
            checker.check_workflow(&raw_text)
        }
        "run-raw" => {
            let previous = std::env::current_dir().map_err(|error| error.to_string())?;
            std::env::set_current_dir(scratch.path()).map_err(|error| error.to_string())?;
            let mut stderr = Vec::new();
            let status = cron_person_verify_release::run(
                ["verify-release".into(), compat::os_string(&raw_text)],
                &mut stdout,
                &mut stderr,
            );
            let restored = std::env::set_current_dir(previous).map_err(|error| error.to_string());
            value = json!({"status": status, "stderr_bytes": base64::engine::general_purpose::STANDARD.encode(stderr)});
            restored.map_err(Into::into)
        }
        "quote" => {
            value = json!(compat::quote(&data));
            Ok(())
        }
        "module" => cron_person_verify_release::buildinfo::parse_module(&input.text)
            .map_err(Into::into)
            .map(|settings| {
                value = text_settings(settings);
            }),
        "injected" => {
            value = json!(compat::injected_version(&input.text));
            Ok(())
        }
        "checksums" => write(&path, input.text.as_bytes()).and_then(|()| {
            match archive::read_checksums(&path) {
                archive::ChecksumRead::Complete(sums) => {
                    value = text_settings(sums);
                    Ok(())
                }
                archive::ChecksumRead::Partial { sums, error } => {
                    value = text_settings(sums);
                    Err(error)
                }
                archive::ChecksumRead::Failed(error) => Err(error),
            }
        }),
        "config" => write(
            &path,
            if input.data.is_some() {
                &data
            } else {
                input.text.as_bytes()
            },
        )
        .and_then(|()| verifier::load_config(&path))
        .map(|config| {
            let builds: Vec<_> = config
                .builds
                .iter()
                .map(|build| {
                    json!({
                        "Binary": build.binary, "Goos": build.goos, "Goarch": build.goarch,
                    })
                })
                .collect();
            value = json!({"ProjectName": config.project_name, "Builds": builds});
        }),
        "identity" => native::identity(&data, &input.version, &input.text),
        "native" => native::inspect(&data, &input.version, &input.os, &input.arch),
        "binary" => {
            if !input.path.is_empty() {
                path = PathBuf::from(&input.path);
                native::check_binary(&path, &input.version, &input.os, &input.arch)
            } else {
                write(&path, &data).and_then(|()| {
                    native::check_binary(&path, &input.version, &input.os, &input.arch)
                })
            }
        }
        "extract" => {
            path = scratch.path().join(&input.name);
            let destination = scratch.path().join("extracted").join(&input.binary);
            write(&path, &data)
                .and_then(|()| archive::extract(&path, &input.binary, &destination))
                .and_then(|()| {
                    std::fs::read(&destination)
                        .map_err(|error| compat::path_error("open", &destination, &error))
                })
                .map(|data| {
                    value = json!(base64::engine::general_purpose::STANDARD.encode(&data));
                })
        }
        "workflow" | "verify" | "assets" => {
            let mut checker = Verifier::production(&mut stdout)?;
            checker.client = fixture_client(&input)?;
            checker.api = input.api;
            checker.token = token;
            checker.config = path.clone();
            match input.op.as_str() {
                "workflow" => checker.check_workflow(&input.text),
                "assets" => checker.check_assets(
                    &input.config.native(),
                    &input.version,
                    &input.assets,
                    scratch.path(),
                ),
                _ => write(&path, input.text.as_bytes())
                    .and_then(|()| checker.verify(&input.version)),
            }
        }
        "running" => verifier::check_running_version(Path::new(&input.path), &input.version),
        "run" => {
            let mut stderr = Vec::new();
            let args = std::iter::once("verify-release".into())
                .chain(input.args.into_iter().map(Into::into));
            let status = cron_person_verify_release::run(args, &mut stdout, &mut stderr);
            value = json!({"status": status, "stderr": String::from_utf8_lossy(&stderr)});
            Ok(())
        }
        _ => Err(format!(
            "unknown test operation {}",
            compat::quote(input.op.as_bytes())
        )
        .into()),
    };
    let error = result.err().unwrap_or_default();
    let prefix = compat::os_bytes(scratch.path().as_os_str());
    let mut error_bytes = Vec::new();
    let mut remaining = error.as_bytes();
    while let Some(at) = remaining
        .windows(prefix.len())
        .position(|part| part == prefix)
    {
        error_bytes.extend_from_slice(&remaining[..at]);
        error_bytes.extend_from_slice(b"<fixture>");
        remaining = &remaining[at + prefix.len()..];
    }
    error_bytes.extend_from_slice(remaining);
    let mut output = json!({"error":String::from_utf8_lossy(&error_bytes),"stdout":String::from_utf8_lossy(&stdout),"value":value});
    if input.op.ends_with("-raw") && !error_bytes.is_empty() {
        output["error_bytes"] =
            json!(base64::engine::general_purpose::STANDARD.encode(error_bytes));
    }
    Ok(output)
}

fn text_settings(settings: std::collections::HashMap<Vec<u8>, Vec<u8>>) -> Value {
    // Match encoding/json's UTF-8 replacement only at the test JSON boundary.
    let settings: std::collections::HashMap<_, _> = settings
        .into_iter()
        .map(|(key, value)| {
            (
                String::from_utf8_lossy(&key).into_owned(),
                String::from_utf8_lossy(&value).into_owned(),
            )
        })
        .collect();
    json!(settings)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let input: Input = serde_json::from_str(&line?)?;
        let output = observe(input).map_err(std::io::Error::other)?;
        serde_json::to_writer(&mut stdout, &output)?;
        writeln!(stdout)?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Input, fixture_client, observe};
    use serde_json::json;

    #[test]
    fn checksum_transport_preserves_partial_maps_and_errors_together() {
        for (prefix, value) in [("", json!({})), ("one  file\n", json!({"file": "one"}))] {
            let input = Input {
                op: "checksums".into(),
                text: format!("{prefix}{}", "x".repeat(65536)),
                ..Input::default()
            };
            assert_eq!(
                observe(input).unwrap(),
                json!({"error": "bufio.Scanner: token too long", "stdout": "", "value": value})
            );
        }
        assert_eq!(
            observe(Input {
                op: "checksums".into(),
                text: "one  file\nmalformed".into(),
                ..Input::default()
            })
            .unwrap(),
            json!({"error": "malformed checksums.txt line \"malformed\"", "stdout": "", "value": null})
        );
    }

    #[test]
    fn malformed_transport_bytes_and_addresses_return_errors_before_execution() {
        for field in ["data", "raw_text", "raw_path", "raw_token"] {
            let input = serde_json::from_value(json!({"op": "checksums", (field): "!"})).unwrap();
            let error = observe(input).unwrap_err();
            assert!(error.contains("Invalid symbol 33"), "{field}: {error}");
        }
        let error = fixture_client(&Input {
            fixture_address: "invalid-address".into(),
            ..Input::default()
        })
        .err()
        .expect("malformed fixture address was accepted");
        assert!(error.contains("invalid socket address syntax"), "{error}");
    }
}
