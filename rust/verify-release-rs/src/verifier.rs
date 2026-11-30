//! Published-release checks in the same phases as the original verifier.
use crate::compat::Diagnostic;
use crate::{archive, compat, native};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const REPO: &str = "alexgorbatchev/cron-person-cli";
const WORKFLOW: &str = "release.yml";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub project_name: String,
    pub builds: Vec<Build>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Build {
    pub binary: String,
    pub goos: Option<Vec<String>>,
    pub goarch: Option<Vec<String>>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Release {
    assets: Vec<Asset>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct WorkflowRun {
    id: i64,
    head_branch: String,
    event: String,
    conclusion: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Runs {
    workflow_runs: Vec<WorkflowRun>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Job {
    name: String,
    conclusion: String,
    started_at: Option<String>,
    completed_at: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Jobs {
    jobs: Vec<Job>,
}

pub fn load_config(path: &Path) -> Result<Config, Diagnostic> {
    let data = fs::read(path).map_err(|error| {
        compat::path_error("open", path, &error).context(Diagnostic::parts([
            b"reading ".as_slice(),
            &compat::os_bytes(path.as_os_str()),
            b": ",
        ]))
    })?;
    // The original consumes one YAML document and ignores subsequent documents.
    // Null/empty input reaches configuration validation with a zero value.
    let mut documents = serde_norway::Deserializer::from_slice(&data);
    let first = documents
        .next()
        .map(Option::<Config>::deserialize)
        .transpose()
        .map_err(|error| {
            Diagnostic::parts([
                b"parsing ".as_slice(),
                &compat::os_bytes(path.as_os_str()),
                format!(": yaml: {error}").as_bytes(),
            ])
        })?;
    let config = first.flatten().unwrap_or_default();
    if config.project_name.is_empty() || config.builds.len() != 1 {
        return Err(Diagnostic::parts([
            compat::os_bytes(path.as_os_str()).as_slice(),
            b" must name the project and declare exactly one build",
        ]));
    }
    Ok(config)
}

pub struct Verifier<'a> {
    pub api: String,
    pub client: ureq::Agent,
    pub token: Vec<u8>,
    pub config: PathBuf,
    pub out: &'a mut dyn Write,
}

impl<'a> Verifier<'a> {
    pub fn production(out: &'a mut dyn Write) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let client = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .max_redirects(10)
            .build()
            .into();
        Self {
            api: "https://api.github.com".into(),
            client,
            token: std::env::var_os("GITHUB_TOKEN")
                .map(|value| compat::os_bytes(&value))
                .unwrap_or_default(),
            config: PathBuf::from(".goreleaser.yml"),
            out,
        }
    }

    fn report(&mut self, message: impl AsRef<[u8]>) {
        let _ = self.out.write_all(b"ok: ");
        let _ = self.out.write_all(message.as_ref());
        let _ = self.out.write_all(b"\n");
    }

    pub fn verify(&mut self, tag: impl AsRef<[u8]>) -> Result<(), Diagnostic> {
        let tag = tag.as_ref();
        let config = load_config(&self.config)?;
        let mut failures = Vec::new();
        if let Err(error) = self.check_workflow(tag) {
            failures.push(error);
        }
        let path = format!("/repos/{REPO}/releases/tags/{}", path_escape(tag));
        let release: Release = match self.get_json(&path) {
            Ok(release) => release,
            Err(error) => {
                failures.push(error);
                return compat::joined(failures);
            }
        };
        let scratch = tempfile::Builder::new()
            .prefix("verify-release-")
            .tempdir()
            .map_err(|error| compat::io_text(&error))?;
        if let Err(error) = self.check_assets(
            &config,
            tag.strip_prefix(b"v").unwrap_or(tag),
            &release.assets,
            scratch.path(),
        ) {
            failures.push(error);
        }
        // Explicit cleanup is checked in qualification; production matches Go's ignored RemoveAll error.
        drop(scratch);
        compat::joined(failures)?;
        self.report(Diagnostic::parts([
            b"release ".as_slice(),
            tag,
            b" verified",
        ]));
        Ok(())
    }

    pub fn check_workflow(&mut self, tag: impl AsRef<[u8]>) -> Result<(), Diagnostic> {
        let tag = tag.as_ref();
        let query = format!("branch={}", query_escape(tag));
        let runs: Runs = self.get_json(&format!(
            "/repos/{REPO}/actions/workflows/{WORKFLOW}/runs?{query}"
        ))?;
        let run = runs
            .workflow_runs
            .iter()
            .find(|run| run.head_branch.as_bytes() == tag && run.event == "push")
            .ok_or_else(|| {
                Diagnostic::parts([format!("no {WORKFLOW} run for tag ").as_bytes(), tag])
            })?;
        if run.conclusion != "success" {
            return Err(format!(
                "{WORKFLOW} run {} concluded {}",
                run.id,
                compat::quote(run.conclusion.as_bytes())
            )
            .into());
        }
        let jobs: Jobs = self.get_json(&format!("/repos/{REPO}/actions/runs/{}/jobs", run.id))?;
        // Go decodes every job timestamp before selecting either required job.
        for job in &jobs.jobs {
            parse_time(job.started_at.as_deref())?;
            parse_time(job.completed_at.as_deref())?;
        }
        let mut by_name = HashMap::new();
        for job in &jobs.jobs {
            by_name.insert(job.name.as_str(), job);
        }
        let (Some(verify), Some(release)) = (by_name.get("verify"), by_name.get("release")) else {
            return Err(format!("run {} lacks a verify or release job", run.id).into());
        };
        if verify.conclusion != "success" || release.conclusion != "success" {
            return Err(format!(
                "run {}: verify {}, release {}",
                run.id,
                compat::quote(verify.conclusion.as_bytes()),
                compat::quote(release.conclusion.as_bytes())
            )
            .into());
        }
        let verify_start = parse_time(verify.started_at.as_deref())?;
        let verify_end = parse_time(verify.completed_at.as_deref())?;
        let release_start = parse_time(release.started_at.as_deref())?;
        let release_end = parse_time(release.completed_at.as_deref())?;
        if release_start < verify_end {
            return Err(format!(
                "run {}: release started {}, before verify completed {}",
                run.id,
                time_string(release_start),
                time_string(verify_end)
            )
            .into());
        }
        self.report(format!(
            "workflow run {}: verify succeeded {}-{}, then release succeeded {}-{}",
            run.id,
            rfc3339(verify_start),
            rfc3339(verify_end),
            rfc3339(release_start),
            rfc3339(release_end)
        ));
        Ok(())
    }

    pub fn check_assets(
        &mut self,
        config: &Config,
        version: impl AsRef<[u8]>,
        assets: &[Asset],
        dir: &Path,
    ) -> Result<(), Diagnostic> {
        let version = version.as_ref();
        let build = config.builds.first().ok_or("configuration has no build")?;
        let mut archives = HashMap::new();
        for os in build.goos.iter().flatten() {
            for arch in build.goarch.iter().flatten() {
                let ext = if os == "windows" { ".zip" } else { ".tar.gz" };
                archives.insert(
                    Diagnostic::parts([
                        config.project_name.as_bytes(),
                        b"_",
                        version,
                        format!("_{os}_{arch}{ext}").as_bytes(),
                    ])
                    .as_bytes()
                    .to_vec(),
                    (os, arch),
                );
                archives.insert(
                    format!("{}_{os}_{arch}{ext}", config.project_name).into_bytes(),
                    (os, arch),
                );
            }
        }
        let mut failures = Vec::new();
        let mut published = HashMap::new();
        for asset in assets {
            published.insert(asset.name.as_bytes().to_vec(), go_join(dir, &asset.name));
            if !archives.contains_key(asset.name.as_bytes()) && asset.name != "checksums.txt" {
                failures.push(format!("unexpected asset {}", asset.name).into());
            }
        }
        for name in archives.keys() {
            if !published.contains_key(name) {
                failures.push(Diagnostic::parts([b"missing asset ".as_slice(), name]));
            }
        }
        let Some(checksums) = published.get(b"checksums.txt".as_slice()) else {
            failures.push("missing asset checksums.txt".into());
            return compat::joined(failures);
        };
        if failures.is_empty() {
            self.report(format!(
                "inventory: {} assets for {} targets",
                assets.len(),
                archives.len() / 2
            ));
        }
        for asset in assets {
            if let Err(error) = self.download(&asset.url, &published[asset.name.as_bytes()]) {
                failures.push(error);
                return compat::joined(failures);
            }
        }
        let sums = match archive::checksums(checksums) {
            Ok(sums) => sums,
            Err(error) => {
                failures.push(error);
                return compat::joined(failures);
            }
        };
        let mismatched = failures.len();
        for (name, path) in &published {
            if name == b"checksums.txt" {
                continue;
            }
            let Some(want) = sums.get(name) else {
                failures.push(Diagnostic::parts([
                    name.as_slice(),
                    b" is not in checksums.txt",
                ]));
                continue;
            };
            let (got, error) = match archive::sha256(path) {
                Ok(sum) => (sum, Diagnostic::from("<nil>")),
                Err(error) => (String::new(), error),
            };
            if got.as_bytes() != want.as_slice() || error != "<nil>" {
                failures.push(Diagnostic::parts([
                    name.as_slice(),
                    format!(": sha256 {got}, checksums.txt says ").as_bytes(),
                    want,
                    b" (",
                    error.as_bytes(),
                    b")",
                ]));
            }
        }
        if failures.len() == mismatched {
            self.report(format!(
                "checksums: {} archives match checksums.txt",
                sums.len()
            ));
        }
        let checked = failures.len();
        for (name, (os, arch)) in &archives {
            let Some(path) = published.get(name) else {
                continue;
            };
            let binary = if *os == "windows" {
                format!("{}.exe", build.binary)
            } else {
                build.binary.clone()
            };
            let extracted = go_join(
                &go_join(&dir.join("extracted"), compat::os_string(name)),
                &binary,
            );
            let check = archive::extract(path, &binary, &extracted)
                .and_then(|()| native::check_binary(&extracted, version, os, arch))
                .and_then(|()| {
                    if (*os).as_str() == host_os() && (*arch).as_str() == host_arch() {
                        check_running_version(&extracted, version)
                    } else {
                        Ok(())
                    }
                });
            if let Err(error) = check {
                failures.push(Diagnostic::parts([
                    name.as_slice(),
                    b": ",
                    error.as_bytes(),
                ]));
            }
        }
        if failures.len() == checked {
            self.report(Diagnostic::parts([
                format!(
                    "binaries: every archive holds {} built for its target with version ",
                    build.binary
                )
                .as_bytes(),
                version,
            ]));
        }
        compat::joined(failures)
    }

    fn get(&self, url: &str, api: bool) -> Result<ureq::http::Response<ureq::Body>, Diagnostic> {
        let authorization = if api && !self.token.is_empty() {
            let bytes = [b"Bearer ".as_slice(), &self.token].concat();
            let value = ureq::http::HeaderValue::from_bytes(&bytes).map_err(|_| {
                format!(
                    "Get {}: net/http: invalid header field value for \"Authorization\"",
                    compat::quote(url.as_bytes())
                )
            })?;
            Some(value)
        } else {
            None
        };
        let started = Instant::now();
        let timeout = self.client.config().timeouts().global;
        let mut current = url.to_owned();
        let mut referer: Option<String> = None;
        let mut stripped = false;
        for sent in 1..=10 {
            // ureq's automatic authorization policy differs from net/http's.
            // Follow GET redirects here, retaining the original timeout budget.
            let remaining = timeout.map(|budget| budget.saturating_sub(started.elapsed()));
            let mut request = self
                .client
                .get(&current)
                .config()
                .max_redirects(0)
                .timeout_global(remaining)
                .build();
            if !stripped && let Some(value) = &authorization {
                request = request.header("Authorization", value.clone());
            }
            if let Some(value) = &referer {
                request = request.header("Referer", value.as_str());
            }
            let mut response = request
                .call()
                .map_err(|error| format!("Get {}: {error}", compat::quote(current.as_bytes())))?;
            if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308)
                && let Some(location) = response.headers().get("Location")
                && !location.as_bytes().is_empty()
            {
                let location = std::str::from_utf8(location.as_bytes()).map_err(|error| {
                    format!(
                        "Get {}: failed to parse Location header: {error}",
                        compat::quote(current.as_bytes())
                    )
                })?;
                let next = redirect_location(&current, location).map_err(|error| {
                    format!(
                        "Get {}: failed to parse Location header {}: {error}",
                        compat::quote(current.as_bytes()),
                        compat::quote(location.as_bytes())
                    )
                })?;
                if sent == 10 {
                    return Err(format!(
                        "Get {}: stopped after 10 redirects",
                        compat::quote(location.as_bytes())
                    )
                    .into());
                }
                stripped |= !redirect_authorized(url, &next)?;
                referer = redirect_referer(&current, &next)?;
                // Match the original's bounded drain before releasing this response.
                if response
                    .headers()
                    .get("Content-Length")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok())
                    .is_none_or(|length| length <= 2048)
                {
                    let _ = std::io::copy(
                        &mut response.body_mut().as_reader().take(2048),
                        &mut std::io::sink(),
                    );
                }
                current = next;
                continue;
            }
            if response.status() != ureq::http::StatusCode::OK {
                return Err(format!("GET {url}: {}", response.status()).into());
            }
            return Ok(response);
        }
        unreachable!("the tenth redirect returns before another request")
    }
    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, Diagnostic> {
        let mut response = self.get(&format!("{}{path}", self.api), true)?;
        // Decode only the first JSON value, as encoding/json.Decoder.Decode does.
        let mut decoder = serde_json::Deserializer::from_reader(response.body_mut().as_reader());
        T::deserialize(&mut decoder)
            .map_err(|error| format!("decoding {path}: {}", json_error(&error)).into())
    }
    fn download(&self, url: &str, path: &Path) -> Result<(), Diagnostic> {
        let mut response = self.get(url, false)?;
        let mut file =
            File::create(path).map_err(|error| compat::path_error("open", path, &error))?;
        let copied = archive::copy_to(&mut response.body_mut().as_reader(), &mut file, path);
        let closed = archive::close(file, path);
        let mut errors = Vec::new();
        if let Err(error) = copied {
            errors.push(error);
        }
        if let Err(error) = closed {
            errors.push(error);
        }
        compat::joined(errors)
    }
}

// Protect escaped octets before reference resolution. The maintained resolver
// treats encoded dots as navigation; net/url resolves only literal dot segments.
fn protected_url(value: &str) -> String {
    let mut output = value.replace('%', "%25");
    // Go accepts and escapes these characters in URL paths. Backslashes remain
    // path bytes, rather than becoming separators as in a WHATWG URL parser.
    let path_end = output.find(['?', '#']).unwrap_or(output.len());
    let authority_start = output
        .find("://")
        .map(|index| index + 3)
        .or_else(|| output.starts_with("//").then_some(2));
    let path_start = authority_start.map_or(0, |authority_start| {
        output[authority_start..path_end]
            .find('/')
            .map_or(path_end, |index| authority_start + index)
    });
    let mut escaped = String::new();
    for character in output[path_start..path_end].chars() {
        if matches!(
            character,
            ' ' | '\\' | '"' | '<' | '>' | '[' | ']' | '^' | '`' | '{' | '|' | '}'
        ) {
            escaped.push_str(&format!("%25{:02X}", character as u8));
        } else {
            escaped.push(character);
        }
    }
    output.replace_range(path_start..path_end, &escaped);
    output
}

fn redirect_location(base: &str, location: &str) -> Result<String, Diagnostic> {
    let mut base =
        fluent_uri::Iri::parse(protected_url(base)).map_err(|(error, _)| error.to_string())?;
    let reference = fluent_uri::IriRef::parse(protected_url(location))
        .map_err(|(error, _)| error.to_string())?;
    // RFC resolution discards the base's last segment before merging. This
    // resolver preserves a final '..' for normalization; Go discards it.
    if reference.scheme().is_none()
        && reference.authority().is_none()
        && !reference.path().is_empty()
        && !reference.path().as_str().starts_with('/')
        && base.path().as_str().ends_with("/..")
    {
        let path_end = base.scheme().as_str().len()
            + 1
            + base
                .authority()
                .map_or(0, |authority| authority.as_str().len() + 2)
            + base.path().as_str().len();
        let mut adjusted = base.into_string();
        adjusted.replace_range(path_end - 2..path_end, "_");
        base = fluent_uri::Iri::parse(adjusted).map_err(|(error, _)| error.to_string())?;
    }
    reference
        .resolve_against(&base.strip_fragment())
        .map(|url| url.as_str().replace("%25", "%"))
        .map_err(|error| error.to_string().into())
}

fn redirect_authorized(initial: &str, destination: &str) -> Result<bool, Diagnostic> {
    let initial =
        fluent_uri::Iri::parse(protected_url(initial)).map_err(|(error, _)| error.to_string())?;
    let destination = fluent_uri::Iri::parse(protected_url(destination))
        .map_err(|(error, _)| error.to_string())?;
    let Some((initial, destination)) = initial.authority().zip(destination.authority()) else {
        return Ok(false);
    };
    let initial_host = initial.as_str().rsplit('@').next().unwrap_or_default();
    let destination_host = destination.as_str().rsplit('@').next().unwrap_or_default();
    if initial_host == destination_host {
        return Ok(true);
    }
    let ascii_host = |host: &str| {
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_ascii() {
            host.to_owned()
        } else {
            idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_owned())
        }
    };
    let initial_host = ascii_host(initial.host());
    let destination_host = ascii_host(destination.host());
    Ok(destination_host == initial_host
        || (!destination_host.contains([':', '%'])
            && destination_host
                .strip_suffix(&initial_host)
                .is_some_and(|prefix| prefix.ends_with('.'))))
}

fn redirect_referer(from: &str, to: &str) -> Result<Option<String>, Diagnostic> {
    let from =
        fluent_uri::Iri::parse(protected_url(from)).map_err(|(error, _)| error.to_string())?;
    let to = fluent_uri::Iri::parse(protected_url(to)).map_err(|(error, _)| error.to_string())?;
    if from.scheme().as_str() == "https" && to.scheme().as_str() == "http" {
        return Ok(None);
    }
    let mut referer = from.strip_fragment().as_str().to_owned();
    if let Some(userinfo) = from.authority().and_then(|authority| authority.userinfo()) {
        let start = referer.find("://").map_or(0, |index| index + 3);
        referer.replace_range(start..start + userinfo.as_str().len() + 1, "");
    }
    Ok(Some(referer.replace("%25", "%")))
}

fn json_error(error: &serde_json::Error) -> String {
    if error.is_eof() {
        "unexpected EOF".into()
    } else {
        error.to_string()
    }
}

pub fn host_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    }
}
pub fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        arch => arch,
    }
}

pub fn check_running_version(path: &Path, version: impl AsRef<[u8]>) -> Result<(), Diagnostic> {
    let version = version.as_ref();
    let output = std::process::Command::new(path)
        .arg("--version")
        .output()
        .map_err(|error| {
            compat::path_error("fork/exec", path, &error).context(b"running --version: ")
        })?;
    if !output.status.success() {
        return Err(format!("running --version: {}", exit_status(output.status)).into());
    }
    let got = compat::trim_space(&output.stdout);
    if got != version {
        return Err(format!(
            "--version printed {}, want {}",
            compat::quote(got),
            compat::quote(version)
        )
        .into());
    }
    Ok(())
}

fn exit_status(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!(
                "signal: {}",
                match signal {
                    1 => "hangup",
                    2 => "interrupt",
                    3 => "quit",
                    6 => "aborted",
                    9 => "killed",
                    11 => "segmentation fault",
                    13 => "broken pipe",
                    15 => "terminated",
                    _ => "unknown signal",
                }
            );
        }
    }
    let code = status.code().unwrap_or(1);
    #[cfg(windows)]
    {
        if code as u32 >= 65536 {
            return format!("exit status 0x{:x}", code as u32);
        }
    }
    format!("exit status {code}")
}

fn parse_time(value: Option<&str>) -> Result<OffsetDateTime, Diagnostic> {
    value.map_or_else(
        || {
            OffsetDateTime::from_unix_timestamp(-62135596800)
                .map_err(|error| error.to_string().into())
        },
        |value| OffsetDateTime::parse(value, &Rfc3339).map_err(|error| error.to_string().into()),
    )
}
fn rfc3339(time: OffsetDateTime) -> String {
    let time = time.replace_nanosecond(0).unwrap_or(time);
    // Go's RFC3339 formats the zero year with four digits.
    time.format(&Rfc3339).unwrap_or_default()
}
fn time_string(time: OffsetDateTime) -> String {
    let offset = time.offset().whole_seconds();
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.unsigned_abs();
    let zone = if offset == 0 { " UTC" } else { "" };
    let fraction = if time.nanosecond() == 0 {
        String::new()
    } else {
        format!(".{:09}", time.nanosecond())
            .trim_end_matches('0')
            .to_owned()
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}{fraction} {sign}{:02}{:02}{zone}",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute(),
        time.second(),
        offset / 3600,
        offset / 60 % 60
    )
}

fn path_escape(tag: &[u8]) -> String {
    let mut result = String::new();
    for &byte in tag {
        if byte.is_ascii_alphanumeric() || b"-_.~$&+:=@".contains(&byte) {
            result.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(result, "%{byte:02X}");
        }
    }
    result
}

fn query_escape(value: &[u8]) -> String {
    let mut result = String::new();
    for &byte in value {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            result.push(char::from(byte));
        } else if byte == b' ' {
            result.push('+');
        } else {
            use std::fmt::Write as _;
            let _ = write!(result, "%{byte:02X}");
        }
    }
    result
}

fn go_join(base: &Path, tail: impl AsRef<std::ffi::OsStr>) -> PathBuf {
    // filepath.Join cleans the combined path; a later leading slash does not reset it.
    let mut combined = base.as_os_str().to_os_string();
    combined.push(std::path::MAIN_SEPARATOR.to_string());
    combined.push(tail);
    let mut result = PathBuf::new();
    for component in Path::new(&combined).components() {
        match component {
            std::path::Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
mod redirect_contracts {
    use super::{redirect_authorized, redirect_location, redirect_referer};

    #[test]
    fn go_sensitive_header_scope_is_scheme_independent_and_case_sensitive() {
        for (initial, destination, allowed) in [
            (
                "https://api.example.test/a",
                "http://api.example.test/b",
                true,
            ),
            (
                "http://api.example.test/a",
                "https://api.example.test/b",
                true,
            ),
            (
                "https://example.test:443/a",
                "https://child.example.test:8443/b",
                true,
            ),
            ("http://example.test/a", "http://example.test:81/b", true),
            ("http://EXAMPLE.test/a", "http://example.test/b", false),
            ("http://example.test/a", "http://notexample.test/b", false),
            (
                "http://example.test/a",
                "http://example.test.attacker/b",
                false,
            ),
            ("http://[::1]/a", "http://[::1]:81/b", true),
            (
                "http://bücher.example/a",
                "http://child.xn--bcher-kva.example/b",
                true,
            ),
        ] {
            assert_eq!(
                redirect_authorized(initial, destination).unwrap(),
                allowed,
                "{initial} -> {destination}"
            );
        }
    }

    #[test]
    fn go_relative_resolution_preserves_encoded_dots_and_path_bytes() {
        for (location, expected) in [
            ("../next?x=1", "http://example.test/next?x=1"),
            ("%2e%2e/next", "http://example.test/a/%2e%2e/next"),
            ("next\\part", "http://example.test/a/next%5Cpart"),
            ("next part", "http://example.test/a/next%20part"),
            ("?x=1", "http://example.test/a/current?x=1"),
            (
                "//child.example.test/next",
                "http://child.example.test/next",
            ),
        ] {
            assert_eq!(
                redirect_location("http://example.test/a/current#fragment", location).unwrap(),
                expected
            );
        }
        assert_eq!(
            redirect_referer(
                "http://user:password@example.test/a#secret",
                "http://example.test/b"
            )
            .unwrap(),
            Some("http://example.test/a".into())
        );
        assert_eq!(
            redirect_referer("https://example.test/a", "http://example.test/b").unwrap(),
            None
        );
        assert_eq!(
            redirect_location("http://example.test/a/b/..", "next").unwrap(),
            "http://example.test/a/b/next"
        );
    }
}
