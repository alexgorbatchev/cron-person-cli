//! Explicit real-cron acceptance: `cargo test --test daemon -- --ignored --nocapture`.
//! Requires Docker, GNU timeout, an existing Debian cron image, and four supplied binaries.

use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const PROJECT: &str = "/home/tester/project";
const OUTPUT: &str = "/home/tester/out";
const BINARY: &str = "/opt/cron-person/cron-person";
const MOVED: &str = "/opt/cron-person-moved/cron-person";
const PERSONAL: &str = "@yearly personal-job";
const FIRE_TIMEOUT: Duration = Duration::from_secs(150);
const STAGES: [&str; 8] = [
    "setup",
    "first-fire",
    "changed-refused",
    "revoked-refused",
    "upgraded-fire",
    "moved-fire",
    "personal-preserved",
    "no-fallback",
];

#[test]
#[ignore = "explicit real Debian cron test: Docker and genuinely versioned binaries required"]
fn current_go_real_debian_cron() -> TestResult {
    exercise("go")
}

#[test]
#[ignore = "explicit real Debian cron test: Docker and genuinely versioned binaries required"]
fn native_rust_real_debian_cron() -> TestResult {
    exercise("rust")
}

fn required(name: &str) -> TestResult<String> {
    env::var(name).map_err(|error| io::Error::other(format!("required {name}: {error}")).into())
}

/// GNU timeout owns the Docker client's process group, including timed-out CLI descendants.
/// The owning container is removed separately; terminating `docker exec` alone cannot do that.
fn docker(args: &[&str]) -> TestResult<Vec<u8>> {
    let output = Command::new("timeout")
        .args(["--signal=TERM", "--kill-after=5s", "40s", "docker"])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "docker {args:?}: {}; stdout={}; stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(output.stdout)
}

struct Daemon {
    name: String,
    implementation: &'static str,
    binary: &'static str,
    evidence: PathBuf,
    active: bool,
}

impl Daemon {
    fn start(implementation: &'static str) -> TestResult<Self> {
        if !cfg!(target_os = "linux") {
            return Err("real Debian cron acceptance requires a native Linux host".into());
        }
        let owner = required("CRON_PERSON_DAEMON_RUN_ID")?;
        if owner.is_empty()
            || owner.len() > 100
            || !owner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(
                "CRON_PERSON_DAEMON_RUN_ID must contain 1..100 ASCII letters/digits/hyphens".into(),
            );
        }
        let evidence = PathBuf::from(required("CRON_PERSON_DAEMON_EVIDENCE")?);
        fs::create_dir_all(&evidence)?;
        let mut daemon = Self {
            name: format!("cron-person-daemon-{owner}-{implementation}"),
            implementation,
            binary: BINARY,
            evidence,
            active: true,
        };
        // Install the guard before run: a failed/timeout response can still create a container.
        let result = docker(&[
            "run",
            "--detach",
            "--name",
            &daemon.name,
            "--label",
            &format!("org.cronperson.daemon-run={owner}"),
            &required("CRON_PERSON_DAEMON_IMAGE")?,
        ]);
        if let Err(error) = result {
            if let Err(cleanup) = daemon.cleanup() {
                return Err(format!("{error}; container cleanup failed: {cleanup}").into());
            }
            return Err(error);
        }
        Ok(daemon)
    }

    fn script(&self, user: &str, script: &str) -> TestResult<String> {
        let bytes = docker(&[
            "exec",
            "--user",
            user,
            "--env",
            "HOME=/home/tester",
            "--env",
            "AGENT=1",
            "--env",
            "CRON_PERSON_GO_REFERENCE=/missing-original/cron-person",
            "--env",
            "RUST_ANYTHING_FALLBACK_LOG=/home/tester/fallback.log",
            &self.name,
            "sh",
            "-c",
            script,
        ])?;
        Ok(String::from_utf8(bytes)?)
    }

    fn user(&self, script: &str) -> TestResult<String> {
        self.script("tester", script)
    }

    fn install(&self, source: &Path) -> TestResult {
        self.script("root", "mkdir -p /opt/cron-person")?;
        let staged = format!("{}:{BINARY}.new", self.name);
        let source = source
            .to_str()
            .ok_or("Docker cp binary path is not UTF-8")?;
        docker(&["cp", source, &staged])?;
        self.script(
            "root",
            &format!("chmod 755 {BINARY}.new && mv {BINARY}.new {BINARY}"),
        )?;
        Ok(())
    }

    fn count(&self) -> TestResult<usize> {
        Ok(self
            .user(&format!("touch {OUTPUT} && wc -l < {OUTPUT}"))?
            .trim()
            .parse()?)
    }

    fn history(&self) -> TestResult<Vec<String>> {
        Ok(self
            .user(&format!("{} task history --limit 0", self.binary))?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    fn blocked(&self) -> TestResult<usize> {
        Ok(self
            .history()?
            .iter()
            .filter(|row| row.contains("status: blocked"))
            .count())
    }

    fn blocked_reason(&self, reason: &str) -> TestResult {
        let history = self.history()?;
        let row = history.first().ok_or("refused run has no history row")?;
        let id = history_id(row)?;
        let log = self.user(&format!(
            "{} task log '{}'",
            self.binary,
            id.replace('\'', "'\\''")
        ))?;
        assert!(
            log.contains(reason),
            "blocked log lacks {reason:?}: {log:?}"
        );
        Ok(())
    }

    fn wait_for(
        &self,
        description: &str,
        mut condition: impl FnMut() -> TestResult<bool>,
    ) -> TestResult {
        let started = Instant::now();
        loop {
            if condition()? {
                return Ok(());
            }
            if started.elapsed() >= FIRE_TIMEOUT {
                return Err(format!(
                    "{description} exceeded {FIRE_TIMEOUT:?}; crontab={:?}; history={:?}",
                    self.user("crontab -l"),
                    self.history()
                )
                .into());
            }
            thread::sleep(Duration::from_secs(2));
        }
    }

    fn stage(&self, name: &str, started: Instant) -> TestResult {
        let mut file = OpenOptions::new().create(true).append(true).open(
            self.evidence
                .join(format!("{}-stages.jsonl", self.implementation)),
        )?;
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "stage": name, "seconds": started.elapsed().as_secs_f64(), "accepted": true
            })
        )?;
        file.flush()?;
        eprintln!("{} {name}: {:?}", self.implementation, started.elapsed());
        Ok(())
    }

    fn cleanup(&mut self) -> TestResult {
        if self.active {
            docker(&["rm", "--force", "--volumes", &self.name])?;
            self.active = false;
        }
        Ok(())
    }
}

fn history_id(row: &str) -> TestResult<&str> {
    row.strip_prefix("id: ")
        .and_then(|row| row.split('\t').next())
        .filter(|id| !id.is_empty() && !id.contains('\0'))
        .ok_or_else(|| io::Error::other(format!("invalid history row: {row:?}")).into())
}

#[test]
fn full_history_identifiers_preserve_timestamp_punctuation() -> TestResult {
    let id = "20261129T150405.123456Z-0123456789abcdef";
    assert_eq!(history_id(&format!("id: {id}\tstatus: blocked"))?, id);
    assert!(history_id("status: blocked").is_err());
    assert!(history_id("id: \tstatus: blocked").is_err());
    Ok(())
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            eprintln!("owned daemon container cleanup failed: {error}");
        }
    }
}

fn binary(implementation: &str, version: &str) -> TestResult<PathBuf> {
    let key = format!(
        "CRON_PERSON_DAEMON_{}_{}",
        implementation.to_ascii_uppercase(),
        version
    );
    let path = fs::canonicalize(required(&key)?)?;
    if !path.is_file() {
        return Err(format!("{key} is not a file: {}", path.display()).into());
    }
    Ok(path)
}

fn exercise(implementation: &'static str) -> TestResult {
    let initial = binary(implementation, "INITIAL")?;
    let upgraded = binary(implementation, "UPGRADED")?;
    assert_ne!(
        fs::read(&initial)?,
        fs::read(&upgraded)?,
        "upgrade must use a different binary"
    );
    let mut daemon = Daemon::start(implementation)?;
    let result = scenario(&mut daemon, &initial, &upgraded);
    if let Err(error) = &result {
        eprintln!(
            "daemon failure: {error}; container logs: {:?}",
            docker(&["logs", &daemon.name])
        );
    }
    let cleanup = daemon.cleanup();
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => {
            Err(format!("{error}; cleanup also failed: {cleanup}").into())
        }
        (Err(error), _) => Err(error),
        (_, Err(error)) => Err(error),
        _ => Ok(()),
    }
}

fn scenario(daemon: &mut Daemon, initial: &Path, upgraded: &Path) -> TestResult {
    let started = Instant::now();
    daemon.install(initial)?;
    assert_eq!(
        daemon.user(&format!("{BINARY} --version"))?,
        "0.0.0-daemon\n"
    );
    // Set fallback controls in the task environment too, so cron-launched exec is observed.
    daemon.user(&format!(
        "mkdir -p {PROJECT} && cat > {PROJECT}/.cronrc <<'EOF'\n\
GREETING=from-cronrc\n\
CRON_PERSON_GO_REFERENCE=/missing-original/cron-person\n\
RUST_ANYTHING_FALLBACK_LOG=/home/tester/fallback.log\n\
* * * * * printf '%s|%s|%s\\n' \"$PWD\" \"$GREETING\" '100%' >> {OUTPUT}\n\
EOF\n\
printf '%s\\n' '{PERSONAL}' | crontab -"
    ))?;
    daemon.user(&format!(
        "{BINARY} allow {PROJECT} && {BINARY} crontab sync"
    ))?;
    daemon.stage(STAGES[0], started)?;

    let started = Instant::now();
    daemon.wait_for("first scheduled run", || {
        Ok(daemon.count()? >= 1
            && daemon
                .history()?
                .first()
                .is_some_and(|row| row.contains("status: succeeded")))
    })?;
    assert_eq!(
        daemon.user(&format!("head -n 1 {OUTPUT}"))?,
        format!("{PROJECT}|from-cronrc|100%\n")
    );
    let first = daemon.history()?;
    assert!(
        first[0].contains("status: succeeded") && first[0].contains("trigger: cron"),
        "{first:?}"
    );
    daemon.stage(STAGES[1], started)?;

    daemon.user(&format!("printf '# edited\\n' >> {PROJECT}/.cronrc"))?;
    let before = daemon.count()?;
    let started = Instant::now();
    daemon.wait_for("tampered run refusal", || Ok(daemon.blocked()? >= 1))?;
    daemon.blocked_reason("changed")?;
    assert_eq!(daemon.count()?, before, "tampered entry executed");
    daemon.stage(STAGES[2], started)?;

    daemon.user(&format!("{BINARY} deny {PROJECT}"))?;
    let before = daemon.count()?;
    let started = Instant::now();
    daemon.wait_for("revoked run refusal", || Ok(daemon.blocked()? >= 2))?;
    daemon.blocked_reason("unauthorized")?;
    assert_eq!(daemon.count()?, before, "revoked entry executed");
    daemon.stage(STAGES[3], started)?;

    daemon.user(&format!("{BINARY} allow {PROJECT}"))?;
    daemon.install(upgraded)?;
    assert_eq!(
        daemon.user(&format!("{BINARY} --version"))?,
        "0.0.1-daemon\n"
    );
    let before = daemon.count()?;
    let started = Instant::now();
    daemon.wait_for("in-place upgraded fire", || Ok(daemon.count()? > before))?;
    daemon.stage(STAGES[4], started)?;

    daemon.script(
        "root",
        &format!("mkdir -p /opt/cron-person-moved && cp {BINARY} {MOVED} && chmod 755 {MOVED}"),
    )?;
    daemon.user(&format!("{MOVED} crontab sync"))?;
    daemon.script("root", &format!("rm {BINARY}"))?;
    daemon.binary = MOVED;
    let table = daemon.user("crontab -l")?;
    assert!(
        table.contains(&format!("'{MOVED}'")),
        "moved binary missing from {table:?}"
    );
    assert!(
        !table.contains(&format!("'{BINARY}'")),
        "removed binary retained in {table:?}"
    );
    let before = daemon.count()?;
    let started = Instant::now();
    daemon.wait_for("moved binary fire", || Ok(daemon.count()? > before))?;
    daemon.stage(STAGES[5], started)?;

    let started = Instant::now();
    daemon.user(&format!("{MOVED} crontab uninstall"))?;
    assert_eq!(daemon.user("crontab -l")?.trim_end_matches('\n'), PERSONAL);
    daemon.stage(STAGES[6], started)?;

    let started = Instant::now();
    daemon
        .user("test ! -e /missing-original/cron-person && test ! -s /home/tester/fallback.log")?;
    daemon.stage(STAGES[7], started)
}
