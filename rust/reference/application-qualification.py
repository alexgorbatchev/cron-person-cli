"""Qualify the assembled migration CLI against a fresh, attributed Go executable.

Invoke with uv run --no-project python. Dependency fetching belongs to setup;
qualification runs offline and retains failures instead of treating fallback as a pass.
"""
import argparse
import hashlib
import importlib.util
import json
import signal
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("native_ci", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)
REPLAY_SPEC = importlib.util.spec_from_file_location("application_replay", ROOT / "rust/reference/application-replay.py")
REPLAY = importlib.util.module_from_spec(REPLAY_SPEC)
REPLAY_SPEC.loader.exec_module(REPLAY)
CAPACITY_SPEC = importlib.util.spec_from_file_location("application_capacity", ROOT / "rust/reference/application-capacity.py")
CAPACITY = importlib.util.module_from_spec(CAPACITY_SPEC)
CAPACITY_SPEC.loader.exec_module(CAPACITY)
HISTORY_SPEC = importlib.util.spec_from_file_location("history_build", ROOT / "rust/reference/history-build.py")
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


class Cancelled(BaseException):
    def __init__(self, number):
        super().__init__(f"application qualification cancelled by signal {number}")


def qualify(evidence, tool):
    run = NATIVE.Run(SimpleNamespace(evidence=evidence, target="x86_64-unknown-linux-gnu",
                                     goos="linux", goarch="amd64", runner_arch="X64"))
    failures = []
    complete = False
    replay = REPLAY.ApplicationReplay(run, tool)

    def attempt(name, operation):
        try:
            return operation()
        except Exception as error:  # noqa: BLE001 -- retain unexpected stage failures and continue independent checks.
            (run.state / (name + "-failure.log")).write_text(str(error) + "\n")
            failures.append({"name": name, "error": str(error)})
            return None

    def check(name, argv, timeout=360, env=None):
        return attempt(name, lambda: run.command(name, argv, timeout=timeout, env=env))

    try:
        run.identity()
        identity_path = run.state / "identity.json"
        identity = json.loads(identity_path.read_text())
        identity.pop("coverage_limits", None)
        identity["scope"] = "assembled application on native Linux x64; library and other host qualification are separate"
        identity_path.write_text(json.dumps(identity, indent=2) + "\n")
        tracked = run.command("tracked-source-paths", ["git", "ls-files", "-z"])
        sources = sorted(path.decode() for path in tracked.split(b"\0") if path and (
            path in (b"go.mod", b"go.sum") or
            path.endswith(b".go") and path.startswith((b"cmd/", b"internal/")) or
            path.startswith(b"cmd/cron-person/dashboard-assets/")))
        before = {name: digest(ROOT / name) for name in sources}
        reference = ROOT / "bin/cron-person-go-reference"
        reference.parent.mkdir(exist_ok=True)
        history_build = HISTORY.capture(run.command, run.env)
        timezone_oracle = HISTORY.oracle(run.command, run.env, reference.parent)
        built = check("build-current-go-reference", ["go", "build", "-o", reference,
                                                     "./cmd/cron-person"])
        if built is None:
            return failures
        provenance = {"sources": before, "binary_sha256": digest(reference),
                      "history_build": history_build, "timezone_oracle": timezone_oracle,
                      "go_build_info": run.command("go-build-info", ["go", "version", "-m", reference]).decode()}
        (run.state / "go-reference.json").write_text(json.dumps(provenance, indent=2) + "\n")
        run.env["CRON_PERSON_TEST_GO_REFERENCE"] = str(reference)
        missing = run.state / "absent-native-go-reference"
        if missing.exists() or missing.is_symlink():
            raise ValueError("native fallback guard path must be absent")
        run.env["CRON_PERSON_GO_REFERENCE"] = str(missing)
        attempt("replay-tool-identity", replay.tool_identity)
        attempt("fresh-go-cli-replay", lambda: replay.replay("fresh-go-cli-replay", reference))
        cargo = ["cargo", "--manifest-path", "rust/app/Cargo.toml"]
        # Cargo's verb precedes its manifest argument.
        def command(verb, *args):
            return [cargo[0], verb, *cargo[1:], *args]
        check("app-format", command("fmt", "--all", "--", "--check"))
        check("app-binary", command("build", "--locked", "--offline"), 900)
        check("app-clippy", command("clippy", "--locked", "--offline", "--all-targets", "--", "-D", "warnings"), 900)
        check("app-tests", command("test", "--locked", "--offline", "--no-fail-fast"), 900)
        shared = ["--manifest-path", "rust/go-timezone-rs/Cargo.toml"]
        check("shared-timezone-format", ["cargo", "fmt", *shared, "--all", "--", "--check"])
        check("shared-timezone-clippy", ["cargo", "clippy", *shared, "--locked", "--offline",
              "--all-targets", "--", "-D", "warnings"], 900)
        check("shared-timezone-tests", ["cargo", "test", *shared, "--locked", "--offline", "--lib"], 900)
        for suite in ("help", "help_parser", "completion"):
            check("app-" + suite + "-fresh-go", command("test", "--locked", "--offline",
                  "--test", suite, "--", "--ignored"), 600)
        attempt("native-cli-replay", lambda: replay.replay("native-cli-replay", run.output / "cron-person", True))
        check("release-notice-tests", ["uv", "run", "--no-project", "python", "-B",
              "-W", "error::ResourceWarning", "scripts/test_rust_notices.py"])
        check("release-notice-freshness", ["uv", "run", "--no-project", "python", "-B",
              "scripts/rust_notices.py", "--check"])
        release_version = "1.2.3-qualification.1+" + run.command(
            "release-source-revision", ["git", "rev-parse", "--short", "HEAD"]).decode().strip()
        release_binary = run.state / "release-candidate/cron-person"
        helper = ["uv", "run", "--no-project", "python", "-B", "scripts/rust_release.py"]
        check("release-candidate-build", [*helper, "build", "--target", "linux/amd64",
              "--version", release_version, "--target-dir", run.target_dir,
              "--output", release_binary], 2100)
        check("release-candidate-verify", [*helper, "verify-binary", "--target", "linux/amd64",
              "--version", release_version, "--binary", release_binary, "--run"])
        check("release-helper-tests", ["uv", "run", "--no-project", "python", "-B",
              "-W", "error::ResourceWarning", "scripts/test_rust_release.py"], env=dict(run.env,
              CRON_PERSON_REQUIRE_LINKED_RELEASE="1", CRON_PERSON_RUST_RELEASE_BINARY=str(release_binary),
              CRON_PERSON_RUST_RELEASE_VERSION=release_version, CRON_PERSON_RUST_RELEASE_TARGET="linux/amd64"))
        capacity_reference = ROOT / "bin/cron-person-go-capacity-reference"
        check("build-capacity-go-reference", ["go", "build", "-ldflags", "-X main.version=" + release_version,
              "-o", capacity_reference, "./cmd/cron-person"])
        check("capacity-go-build-info", ["go", "version", "-m", capacity_reference])
        attempt("paired-application-capacity", lambda: CAPACITY.measure(run, capacity_reference, release_binary))
        after = {name: digest(ROOT / name) for name in sources}
        if before != after:
            raise RuntimeError("Go reference sources changed during qualification")
        check("qualification-left-source-clean", ["git", "diff", "--exit-code"])
        complete = True
    except BaseException as error:
        failures.append({"name": "qualification", "error": str(error)})
        if not isinstance(error, Exception):
            raise
    finally:
        (run.state / "application-result.json").write_text(
            json.dumps({"complete": complete, "failures": failures, "commands": run.results,
                        "acceptance": "Linux assembled CLI, recorded replay and candidate release checks only; six-host and standalone acceptance remain required"},
                       indent=2) + "\n")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    arguments = parser.parse_args()
    def cancel(number, _frame):
        raise Cancelled(number)
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        errors = qualify(arguments.evidence, arguments.tool)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for error in errors:
        print(f"{error['name']}: {error['error']}")
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
