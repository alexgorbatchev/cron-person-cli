//! Test-only transport. Each operation calls the real library boundary.
use base64::Engine;
use cron_person_verify_release::{
    archive, compat, native,
    verifier::{self, Asset, Config, Verifier},
};
use serde::Deserialize;
use serde_json::{Value, json};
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
            project_name: self.project_name.clone(),
            builds: self
                .builds
                .iter()
                .map(|build| verifier::Build {
                    binary: build.binary.clone(),
                    goos: build.goos.clone(),
                    goarch: build.goarch.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Debug)]
struct FixtureResolver(std::net::SocketAddr);

impl ureq::unversioned::resolver::Resolver for FixtureResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        if !uri
            .host()
            .is_some_and(|host| host.ends_with(".verifier.test"))
        {
            return Err(ureq::Error::HostNotFound);
        }
        let mut addresses = self.empty();
        addresses.push(self.0);
        Ok(addresses)
    }
}

fn fixture_client(address: &str) -> Result<ureq::Agent, compat::Diagnostic> {
    // Fixture servers are loopback-only and must never inherit a network proxy.
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .http_status_as_error(false)
        .build();
    if address.is_empty() {
        return Ok(config.into());
    }
    let address = address
        .parse()
        .map_err(|error: std::net::AddrParseError| error.to_string())?;
    Ok(ureq::Agent::with_parts(
        config,
        ureq::unversioned::transport::DefaultConnector::default(),
        FixtureResolver(address),
    ))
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
    let write = |path: &Path, data: &[u8]| {
        std::fs::write(path, data).map_err(|error| compat::path_error("open", path, &error))
    };
    let result: Result<(), compat::Diagnostic> = match input.op.as_str() {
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
            let mut checker = Verifier::production(&mut stdout);
            checker.client = fixture_client(&input.fixture_address)?;
            checker.api = input.api;
            checker.token = input.token.into_bytes();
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
        "config" => write(&path, input.text.as_bytes())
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
            let mut checker = Verifier::production(&mut stdout);
            checker.client = fixture_client(&input.fixture_address)?;
            checker.api = input.api;
            checker.token = input.token.into_bytes();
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
    use super::{Input, observe};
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
}
