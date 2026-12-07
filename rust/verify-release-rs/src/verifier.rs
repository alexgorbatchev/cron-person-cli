//! Published-release checks in the same phases as the original verifier.
use crate::compat::Diagnostic;
use crate::config_string::ConfigString;
use crate::{api_json, archive, compat, native, transport};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use time::OffsetDateTime;

const REPO: &str = "alexgorbatchev/cron-person-cli";
const WORKFLOW: &str = "release.yml";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub project_name: ConfigString,
    pub builds: Vec<Build>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Build {
    pub binary: ConfigString,
    pub goos: Option<Vec<ConfigString>>,
    pub goarch: Option<Vec<ConfigString>>,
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
    tag_name: String,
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
    started_at: Option<Vec<u8>>,
    completed_at: Option<Vec<u8>>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Jobs {
    jobs: Vec<Job>,
    total_count: i64,
}

impl api_json::Response for WorkflowRun {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let fields = match node.object(context, "main.workflowRun") {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            let name = api_json::field(&name);
            let field = context.field("workflowRun", &name);
            let decoded = match name.as_str() {
                "id" => value.integer(&mut result.id, &field),
                "head_branch" => value.string(&mut result.head_branch, &field),
                "event" => value.string(&mut result.event, &field),
                "conclusion" => value.string(&mut result.conclusion, &field),
                _ => {
                    value.discard();
                    Ok(())
                }
            };
            api_json::record(first, decoded)?;
        }
        Ok(())
    }
}
impl api_json::Response for Asset {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let fields = match node.object(context, "main.asset") {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            let name = api_json::field(&name);
            let field = context.field("asset", &name);
            let decoded = match name.as_str() {
                "name" => value.string(&mut result.name, &field),
                "browser_download_url" => value.string(&mut result.url, &field),
                _ => {
                    value.discard();
                    Ok(())
                }
            };
            api_json::record(first, decoded)?;
        }
        Ok(())
    }
}
const JOB_TYPE: &str = r#"struct { Name string "json:\"name\""; Conclusion string "json:\"conclusion\""; StartedAt time.Time "json:\"started_at\""; CompletedAt time.Time "json:\"completed_at\"" }"#;
impl api_json::Response for Job {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let fields = match node.object(context, JOB_TYPE) {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            let name = api_json::field(&name);
            let field = context.field("", &name);
            let decoded = match name.as_str() {
                "name" => value.string(&mut result.name, &field),
                "conclusion" => value.string(&mut result.conclusion, &field),
                "started_at" => value.timestamp(&mut result.started_at),
                "completed_at" => value.timestamp(&mut result.completed_at),
                _ => {
                    value.discard();
                    Ok(())
                }
            };
            api_json::record(first, decoded)?;
        }
        Ok(())
    }
}
fn response_list<T: api_json::Response>(
    node: api_json::Node,
    context: &api_json::Context,
    ty: &str,
    result: &mut Vec<T>,
    first: &mut Option<Diagnostic>,
) -> Result<(), Diagnostic> {
    if matches!(&node, api_json::Node::Null) {
        result.clear();
        return Ok(());
    }
    let values = match node.array(context, ty) {
        Ok(values) => values,
        Err(error) => return api_json::record(first, Err(error)),
    };
    let length = values.len();
    for (index, value) in values.enumerate() {
        if index == result.len() {
            result.push(T::default());
        }
        // Keep successful assignments even when an element saves a type error.
        T::project(value, &mut result[index], context, first)?;
    }
    result.truncate(length);
    Ok(())
}
impl api_json::Response for Runs {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let fields = match node.object(
            context,
            r#"struct { Runs []main.workflowRun "json:\"workflow_runs\"" }"#,
        ) {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            if api_json::field(&name) == "workflow_runs" {
                response_list(
                    value,
                    &context.field("", "workflow_runs"),
                    "[]main.workflowRun",
                    &mut result.workflow_runs,
                    first,
                )?;
            } else {
                value.discard();
            }
        }
        Ok(())
    }
}
impl api_json::Response for Release {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let fields = match node.object(context, "main.release") {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            let name = api_json::field(&name);
            let field = context.field("release", &name);
            match name.as_str() {
                "tag_name" => api_json::record(first, value.string(&mut result.tag_name, &field))?,
                "assets" => {
                    response_list(value, &field, "[]main.asset", &mut result.assets, first)?
                }
                _ => value.discard(),
            }
        }
        Ok(())
    }
}
impl api_json::Response for Jobs {
    fn project(
        node: api_json::Node,
        result: &mut Self,
        context: &api_json::Context,
        first: &mut Option<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let slice_type = format!("[]{JOB_TYPE}");
        let root_type = format!(
            "struct {{ Jobs {slice_type} \"json:\\\"jobs\\\"\"; TotalCount int64 \"json:\\\"total_count\\\"\" }}"
        );
        let fields = match node.object(context, &root_type) {
            Ok(fields) => fields,
            Err(error) => return api_json::record(first, Err(error)),
        };
        for (name, value) in fields {
            match api_json::field(&name).as_str() {
                "jobs" => response_list(
                    value,
                    &context.field("", "jobs"),
                    &slice_type,
                    &mut result.jobs,
                    first,
                )?,
                "total_count" => api_json::record(
                    first,
                    value.integer(&mut result.total_count, &context.field("", "total_count")),
                )?,
                _ => value.discard(),
            }
        }
        Ok(())
    }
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
    let config = crate::config_yaml::decode(&data).map_err(|error| {
        Diagnostic::parts([
            b"parsing ".as_slice(),
            &compat::os_bytes(path.as_os_str()),
            format!(": {error}").as_bytes(),
        ])
    })?;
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
    pub client: transport::Client,
    pub token: Vec<u8>,
    pub config: PathBuf,
    pub out: &'a mut dyn Write,
}

impl<'a> Verifier<'a> {
    pub fn production(out: &'a mut dyn Write) -> Result<Self, Diagnostic> {
        let client = transport::Client::production()?;
        Ok(Self {
            api: "https://api.github.com".into(),
            client,
            token: std::env::var_os("GITHUB_TOKEN")
                .map(|value| compat::os_bytes(&value))
                .unwrap_or_default(),
            config: PathBuf::from(".goreleaser.yml"),
            out,
        })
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
        let jobs_path = format!("/repos/{REPO}/actions/runs/{}/jobs", run.id);
        let mut jobs: Jobs = self.get_json(&jobs_path)?;
        for page in 2.. {
            if jobs.jobs.len() as i64 >= jobs.total_count {
                break;
            }
            let next: Jobs = self.get_json(&format!("{jobs_path}?page={page}"))?;
            if next.jobs.is_empty() {
                break;
            }
            jobs.jobs.extend(next.jobs);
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
            let prefix = format!("run {}: release started ", run.id);
            let started = time_string(release_start, release.started_at.as_deref());
            let completed = time_string(verify_end, verify.completed_at.as_deref());
            return Err(Diagnostic::parts([
                prefix.as_bytes(),
                started.as_bytes(),
                b", before verify completed ",
                completed.as_bytes(),
            ]));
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
        let mut archives = std::collections::BTreeMap::new();
        for os in build.goos.iter().flatten() {
            for arch in build.goarch.iter().flatten() {
                let ext = if os == "windows" {
                    b".zip".as_slice()
                } else {
                    b".tar.gz".as_slice()
                };
                let suffix = [b"_".as_slice(), os.as_bytes(), b"_", arch.as_bytes(), ext].concat();
                archives.insert(
                    Diagnostic::parts([config.project_name.as_bytes(), b"_", version, &suffix])
                        .as_bytes()
                        .to_vec(),
                    (os, arch),
                );
                archives.insert(
                    [config.project_name.as_bytes(), &suffix].concat(),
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
            let binary = if os.as_bytes() == b"windows" {
                [build.binary.as_bytes(), b".exe"].concat()
            } else {
                build.binary.as_bytes().to_vec()
            };
            let extracted = go_join(
                &go_join(&dir.join("extracted"), compat::os_string(name)),
                compat::os_string(&binary),
            );
            let check = archive::extract(path, &binary, &extracted)
                .and_then(|()| native::check_binary(&extracted, version, os, arch))
                .and_then(|()| {
                    if os.as_bytes() == host_os().as_bytes()
                        && arch.as_bytes() == host_arch().as_bytes()
                    {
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
                b"binaries: every archive holds ".as_slice(),
                build.binary.as_bytes(),
                b" built for its target with version ",
                version,
            ]));
        }
        compat::joined(failures)
    }

    fn get(&self, url: &str, api: bool) -> Result<transport::Response, Diagnostic> {
        let authorization = if api && !self.token.is_empty() {
            let bytes = [b"Bearer ".as_slice(), &self.token].concat();
            http::HeaderValue::from_bytes(&bytes).map_err(|_| {
                format!(
                    "Get {}: net/http: invalid header field value for \"Authorization\"",
                    compat::quote(url.as_bytes())
                )
            })?;
            // net/http validates before textproto trims the value for the wire.
            // Only SP/HTAB can survive validation at either edge.
            let bytes = bytes.trim_ascii_start().trim_ascii_end();
            Some(http::HeaderValue::from_bytes(bytes).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let started = Instant::now();
        let timeout = self.client.timeout;
        let mut current = url.to_owned();
        let mut referer: Option<String> = None;
        let mut stripped = false;
        for sent in 1..=10 {
            // Follow Go's GET redirect policy with one timeout budget.
            let remaining = timeout.saturating_sub(started.elapsed());
            let mut response = self
                .client
                .get(
                    &current,
                    if stripped {
                        None
                    } else {
                        authorization.as_ref()
                    },
                    referer.as_deref(),
                    remaining,
                )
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
                    let _ = std::io::copy(&mut response.by_ref().take(2048), &mut std::io::sink());
                }
                current = next;
                continue;
            }
            if response.status() != http::StatusCode::OK {
                return Err(Diagnostic::parts([
                    format!("GET {url}: ").as_bytes(),
                    response.status_text(),
                ]));
            }
            return Ok(response);
        }
        unreachable!("the tenth redirect returns before another request")
    }
    #[cfg(feature = "characterization")]
    pub fn fixture_get(&self, url: &str) -> Result<transport::Response, Diagnostic> {
        self.get(url, true)
    }
    fn get_json<T: api_json::Response>(&self, path: &str) -> Result<T, Diagnostic> {
        let mut response = self.get(&format!("{}{path}", self.api), true)?;
        api_json::decode(response.by_ref())
            .map_err(|error| error.context(format!("decoding {path}: ").as_bytes()))
    }
    fn download(&self, url: &str, path: &Path) -> Result<(), Diagnostic> {
        let mut response = self.get(url, false)?;
        let mut file =
            File::create(path).map_err(|error| compat::path_error("open", path, &error))?;
        let copied = archive::copy_to(&mut response.by_ref(), &mut file, path);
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

pub(crate) fn parse_time(value: Option<&[u8]>) -> Result<OffsetDateTime, Diagnostic> {
    value.map_or_else(
        || {
            OffsetDateTime::from_unix_timestamp(-62135596800)
                .map_err(|error| error.to_string().into())
        },
        crate::timestamp::parse_bytes,
    )
}
fn rfc3339(time: OffsetDateTime) -> String {
    let offset = time.offset().whole_seconds();
    let zone = if offset == 0 {
        "Z".into()
    } else {
        let sign = if offset < 0 { '-' } else { '+' };
        let offset = offset.unsigned_abs();
        format!("{sign}{:02}:{:02}", offset / 3600, offset / 60 % 60)
    };
    // Go's Format also renders the accepted +24:00/+24:60 input offsets.
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}
fn time_string(time: OffsetDateTime, raw: Option<&[u8]>) -> Diagnostic {
    let offset = time.offset().whole_seconds();
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.unsigned_abs();
    let zone = crate::timestamp::zone_suffix(time, raw);
    let fraction = if time.nanosecond() == 0 {
        String::new()
    } else {
        format!(".{:09}", time.nanosecond())
            .trim_end_matches('0')
            .to_owned()
    };
    let mut bytes = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}{fraction} {sign}{:02}{:02} ",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute(),
        time.second(),
        offset / 3600,
        offset / 60 % 60
    )
    .into_bytes();
    bytes.extend_from_slice(&zone);
    bytes.into()
}

#[cfg(test)]
#[path = "../tests/support/verifier.rs"]
mod boundary_tests;

#[cfg(test)]
mod response_contracts {
    use super::*;
    fn runs(text: &str) -> Result<Runs, Diagnostic> {
        api_json::decode(text.as_bytes())
    }
    #[test]
    fn fatal_timestamp_drains_later_deep_members_and_elements() {
        let deep = ["[".repeat(9_998), "0".into(), "]".repeat(9_998)].concat();
        for text in [
            format!(r#"{{"jobs":[{{"started_at":"bad"}}],"ignored":{deep}}}"#),
            format!(r#"{{"jobs":[{{"started_at":"bad"}},{deep}]}}"#),
        ] {
            assert_eq!(
                api_json::decode::<Jobs>(text.as_bytes()).err().unwrap(),
                api_json::time_year_error("bad")
            );
        }
    }
    #[test]
    fn nested_context_and_saved_element_assignments_match_go() {
        assert_eq!(
            runs(r#"{"workflow_runs":[false]}"#).err().unwrap(),
            "json: cannot unmarshal bool into Go struct field .workflow_runs of type main.workflowRun"
        );
        let result: Result<Jobs, _> = api_json::decode(br#"{"jobs":[{"name":true}]}"#.as_slice());
        assert_eq!(
            result.err().unwrap(),
            "json: cannot unmarshal bool into Go struct field .jobs.name of type string"
        );
        use api_json::Response;
        let node = crate::json_wire::decode(br#"{"workflow_runs":[{"id":42,"event":true}],"workflow_runs":[{"head_branch":"retained"}]}"#.as_slice()).unwrap();
        let mut value = Runs::default();
        let mut first = None;
        Runs::project(node, &mut value, &api_json::Context::default(), &mut first).unwrap();
        assert!(first.is_some());
        assert_eq!(value.workflow_runs[0].id, 42);
        assert_eq!(value.workflow_runs[0].head_branch, "retained");
    }
    #[test]
    fn retained_r3_response_errors_keep_exact_bytes_and_decode_context() {
        use base64::Engine;
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/r3_responses.json")).unwrap();
        assert_eq!(cases.len(), 7);
        for case in cases {
            let routes = case["routes"].as_object().unwrap();
            let jobs = case["id"].as_str().unwrap().contains("bad-time");
            let (path, route) = routes
                .iter()
                .find(|(path, _)| path.ends_with("/jobs") == jobs)
                .unwrap();
            let bytes = if let Some(body) = route["body"].as_str() {
                base64::engine::general_purpose::STANDARD
                    .decode(body)
                    .unwrap()
            } else {
                serde_json::to_vec(&route["json"]).unwrap()
            };
            let result = if jobs {
                api_json::decode::<Jobs>(bytes.as_slice()).map(|_| ())
            } else {
                api_json::decode::<Runs>(bytes.as_slice()).map(|_| ())
            };
            let actual = match result {
                Err(error) => error.context(format!("decoding {path}: ").as_bytes()),
                Ok(()) => Diagnostic::from(format!(
                    "no release.yml run for tag {}",
                    case["input"]["text"].as_str().unwrap()
                )),
            };
            assert_eq!(
                actual.as_bytes(),
                case["expected"]["error"].as_str().unwrap().as_bytes(),
                "{}",
                case["id"]
            );
        }
    }
    #[test]
    fn null_case_folding_repeated_fields_and_first_value_match_go() {
        assert!(runs("null").unwrap().workflow_runs.is_empty());
        assert!(
            runs(r#"{"workflow_runs":null}"#)
                .unwrap()
                .workflow_runs
                .is_empty()
        );
        let value = runs(r#"{"WORKFLOW_RUNS":[{"ID":42,"id":null,"head_branch":"v1","HEAD_BRANCH":"v2","event":"push"}]} ignored"#).unwrap();
        assert_eq!(value.workflow_runs[0].id, 42);
        assert_eq!(value.workflow_runs[0].head_branch, "v2");
        assert_eq!(runs("").err().unwrap(), "EOF");
        assert_eq!(runs(" \n ").err().unwrap(), "EOF");
        assert_eq!(runs("{").err().unwrap(), "unexpected EOF");
    }
    #[test]
    fn repeated_array_fields_reuse_elements_and_null_clears_the_slice() {
        let value = runs(r#"{"workflow_runs":[{"id":42,"event":"push"},{"id":7}],"workflow_runs":[{"head_branch":"v2"}],"workflow_runs":[null]}"#).unwrap();
        assert_eq!(value.workflow_runs.len(), 1);
        assert_eq!(value.workflow_runs[0].id, 42);
        assert_eq!(value.workflow_runs[0].event, "push");
        assert_eq!(value.workflow_runs[0].head_branch, "v2");
        assert!(
            runs(r#"{"workflow_runs":[{"id":42}],"workflow_runs":null}"#)
                .unwrap()
                .workflow_runs
                .is_empty()
        );
    }
    #[test]
    fn arrays_cannot_be_positional_structs_and_numbers_keep_wire_spelling() {
        assert_eq!(
            runs("[]").err().unwrap(),
            r#"json: cannot unmarshal array into Go value of type struct { Runs []main.workflowRun "json:\"workflow_runs\"" }"#
        );
        assert_eq!(
            runs(r#"{"workflow_runs":[{"id":"bad"}]}"#).err().unwrap(),
            "json: cannot unmarshal string into Go struct field workflowRun.workflow_runs.id of type int64"
        );
        for number in ["1.0", "1e0", "9223372036854775808"] {
            assert_eq!(
                runs(&format!(r#"{{"workflow_runs":[{{"id":{number}}}]}}"#))
                    .err()
                    .unwrap(),
                format!(
                    "json: cannot unmarshal number {number} into Go struct field workflowRun.workflow_runs.id of type int64"
                )
            );
        }
    }
    #[test]
    fn every_timestamp_is_validated_during_decoding_including_unselected_jobs() {
        let expected = "parsing time \"bad\" as \"2006-01-02T15:04:05Z07:00\": cannot parse \"bad\" as \"2006\"";
        for text in [
            r#"{"jobs":[{"name":"ignored","started_at":"bad"}]}"#,
            r#"{"jobs":[{"name":true},{"started_at":"bad"}]}"#,
            r#"{"jobs":[{"completed_at":"bad"},{"name":true}]}"#,
        ] {
            let result: Result<Jobs, _> = api_json::decode(text.as_bytes());
            assert_eq!(result.err().unwrap(), expected);
        }
    }
    #[test]
    fn time_unmarshal_uses_raw_json_string_spelling() {
        let text = r#"{"jobs":[{"started_at":"\u0032026-11-30T01:04:05Z"}]}"#;
        let result: Result<Jobs, _> = api_json::decode(text.as_bytes());
        assert_eq!(
            result.err().unwrap(),
            api_json::time_year_error(r"\u0032026-11-30T01:04:05Z")
        );
    }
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
