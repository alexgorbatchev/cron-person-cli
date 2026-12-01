"""Opt-in, real Debian cron acceptance for freshly versioned Go and native Rust.

Run through uv after fetching locked dependencies and provisioning Docker. This
controller performs real builds and minute-boundary integration; unit tests for
the controller never invoke Docker or represent daemon acceptance.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import platform
import re
import shutil
import signal
import tempfile
import uuid
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("daemon_native_ci", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)
HISTORY_SPEC = importlib.util.spec_from_file_location("history_build", ROOT / "rust/reference/history-build.py")
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)
VERSIONS = (("INITIAL", "0.0.0-daemon"), ("UPGRADED", "0.0.1-daemon"))
STAGES = (
    "setup", "first-fire", "changed-refused", "revoked-refused",
    "upgraded-fire", "moved-fire", "personal-preserved", "no-fallback",
)
LABEL = "org.cronperson.daemon-run"
IMAGE = "cron-person-daemon-fixture:bookworm"
IMAGE_SOURCE = "org.cronperson.daemon-dockerfile-sha256"


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def prepare_image(run):
    source = digest(ROOT / "testdata/daemon/Dockerfile")
    existing = run.command("find-cached-debian-image", [
        "docker", "image", "ls", "--quiet", "--no-trunc", "--filter", f"reference={IMAGE}"])
    if existing.strip():
        label = run.command("cached-debian-image-source", [
            "docker", "image", "inspect", "--format", f'{{{{index .Config.Labels "{IMAGE_SOURCE}"}}}}', IMAGE])
        if label.strip().decode("ascii") != source:
            raise RuntimeError("cached cron image is not attributed to the current Dockerfile")
    else:
        run.command("build-real-debian-cron-image", [
            "docker", "build", "--label", f"{IMAGE_SOURCE}={source}", "--tag", IMAGE,
            "testdata/daemon"], timeout=600)
    run.command("debian-cron-image-identity", ["docker", "image", "inspect", IMAGE])


def build_plan(implementation, version, output):
    if implementation == "go":
        return (["go", "build", "-ldflags", f"-X main.version={version}",
                 "-o", str(output), "./cmd/cron-person"], {"CGO_ENABLED": "0"})
    if implementation == "rust":
        return (["cargo", "build", "--locked", "--offline", "--manifest-path",
                 "rust/app/Cargo.toml", "--bin", "cron-person"],
                {"CRON_PERSON_BUILD_VERSION": version})
    raise ValueError(f"unknown implementation {implementation!r}")


def check_stages(path):
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
    if tuple(row.get("stage") for row in rows) != STAGES:
        raise ValueError(f"missing, duplicate or out-of-order actual daemon stages: {path}")
    if any(row.get("accepted") is not True or
           not isinstance(row.get("seconds"), (int, float)) or
           isinstance(row.get("seconds"), bool) or row["seconds"] < 0 for row in rows):
        raise ValueError(f"invalid daemon stage acceptance/timing: {path}")
    return rows


def owned_containers(run, owner, name):
    if not re.fullmatch(r"[A-Za-z0-9-]{1,100}", owner):
        raise ValueError("invalid daemon owner token")
    result = run.command(name, ["docker", "ps", "--all", "--quiet", "--no-trunc",
                                "--filter", f"label={LABEL}={owner}"], timeout=30)
    identifiers = result.decode("ascii").splitlines()
    if any(not re.fullmatch(r"[0-9a-f]{64}", value) for value in identifiers):
        raise ValueError("Docker returned an invalid owned container ID")
    return identifiers


def cleanup_containers(run, owner):
    identifiers = owned_containers(run, owner, "cleanup-owned-containers-before")
    for identifier in identifiers:
        run.command("cleanup-container-" + identifier[:12],
                    ["docker", "rm", "--force", "--volumes", identifier], timeout=45)
    if owned_containers(run, owner, "cleanup-owned-containers-after"):
        raise RuntimeError("owned daemon containers survived explicit removal")


def cleanup_evidence(evidence):
    identity = evidence / "source-identity.json"
    if not identity.exists():
        # No container can start before this identity is persisted.
        return
    owner = json.loads(identity.read_text(encoding="utf-8"))["owner"]
    run = NATIVE.Run(SimpleNamespace(evidence=evidence / "final-cleanup"))
    cleanup_containers(run, owner)


class Cancelled(BaseException):
    def __init__(self, number):
        self.number = number
        super().__init__(f"daemon qualification cancelled by signal {number}")


def qualify(evidence):
    if platform.system() != "Linux" or platform.machine().lower() not in ("x86_64", "amd64"):
        raise RuntimeError("this hosted daemon target requires native Linux x64, not emulation")
    if evidence.exists():
        raise FileExistsError(f"refusing to reuse daemon evidence: {evidence}")
    run = NATIVE.Run(SimpleNamespace(evidence=evidence))
    failures, provenance, stages = [], {}, {}
    owner = "daemon-" + uuid.uuid4().hex
    run.env["CRON_PERSON_DAEMON_RUN_ID"] = owner
    run.env["CRON_PERSON_DAEMON_EVIDENCE"] = str(run.state)
    run.env["CRON_PERSON_DAEMON_IMAGE"] = IMAGE
    # Unit-selection switches must not turn real native acceptance into Go replay.
    for key in tuple(run.env):
        if key.startswith("RUST_ANYTHING_UNIT_"):
            run.env.pop(key)
    sources, completed = {}, False
    binary_directory = run.state / "binaries"
    binary_directory.mkdir()
    try:
        for program in ("docker", "timeout", "cargo", "go", "rustc"):
            if shutil.which(program) is None:
                raise FileNotFoundError(f"explicit daemon invocation requires {program}")
        run.command("docker-info", ["docker", "info", "--format", "{{json .}}"], timeout=30)
        run.command("timeout-identity", ["timeout", "--version"])
        run.command("rust-identity", ["rustc", "-vV"])
        host = run.command("go-host", ["go", "env", "GOHOSTOS", "GOHOSTARCH"]).splitlines()
        if host != [b"linux", b"amd64"]:
            raise RuntimeError(f"Go host is not native Linux x64: {host!r}")
        history_build = HISTORY.capture(run.command, run.env)
        tracked = run.command("source-paths", ["git", "ls-files", "-z"])
        sources = {name.decode(): digest(ROOT / name.decode())
                   for name in tracked.split(b"\0") if name and (ROOT / name.decode()).is_file()}
        revision = run.command("revision", ["git", "rev-parse", "HEAD"]).decode().strip()
        prepare_image(run)
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="daemon-go-build-", dir=ROOT / ".tmp") as temporary:
            for implementation in ("go", "rust"):
                identities = []
                for position, version in VERSIONS:
                    output = binary_directory / (implementation + "-" + position.lower())
                    argv, overrides = build_plan(implementation, version, output)
                    environment = dict(run.env, **overrides)
                    if implementation == "go":
                        environment["GOTMPDIR"] = temporary
                    run.command(f"build-{implementation}-{position.lower()}", argv,
                                env=environment, timeout=1200)
                    if implementation == "rust":
                        shutil.copy2(run.output / "cron-person", output)
                        run.command(f"inspect-native-{position.lower()}",
                                    ["uv", "run", "--no-project", "python", "-B",
                                     "scripts/rust_release.py", "verify-binary", "--target", "linux/amd64",
                                     "--version", version, "--binary", output, "--run"])
                    else:
                        run.command(f"go-build-info-{position.lower()}", ["go", "version", "-m", output])
                    actual = run.command(f"version-{implementation}-{position.lower()}", [output, "--version"])
                    if actual != (version + "\n").encode("ascii"):
                        raise RuntimeError(f"{implementation} {position} has wrong compile-time version: {actual!r}")
                    identities.append({"position": position, "version": version, "sha256": digest(output)})
                    run.env[f"CRON_PERSON_DAEMON_{implementation.upper()}_{position}"] = str(output)
                if identities[0]["sha256"] == identities[1]["sha256"]:
                    raise RuntimeError(f"{implementation} upgrade has identical binary bytes")
                provenance[implementation] = identities
        (run.state / "source-identity.json").write_text(json.dumps({
            "revision": revision, "sources": sources, "binaries": provenance,
            "history_build": history_build,
            "owner": owner, "scope": "native Linux x64 with real Debian cron; no cross-platform assertion",
        }, indent=2) + "\n", encoding="utf-8")
        run.command("real-debian-cron", ["cargo", "test", "--locked", "--offline",
                    "--manifest-path", "rust/app/Cargo.toml", "--test", "daemon", "--",
                    "--ignored", "--nocapture", "--test-threads=1"], timeout=2100)
        stages = {implementation: check_stages(run.state / (implementation + "-stages.jsonl"))
                  for implementation in ("go", "rust")}
        if any(digest(ROOT / name) != value for name, value in sources.items()):
            raise RuntimeError("source identity changed during daemon qualification")
        completed = True
    except BaseException as error:
        failures.append({"stage": "real-daemon", "error": str(error)})
        if isinstance(error, (KeyboardInterrupt, SystemExit, Cancelled)):
            raise
    finally:
        try:
            cleanup_containers(run, owner)
        except Exception as error:  # noqa: BLE001 -- report cleanup failure without losing the original stage failure.
            failures.append({"stage": "container-cleanup", "error": str(error)})
        # Both versions have finished their last consumer. Hash receipts survive cleanup.
        for binary in binary_directory.iterdir():
            binary.unlink()
        binary_directory.rmdir()
        (run.state / "daemon-result.json").write_text(json.dumps({
            "complete": completed and not failures, "failures": failures,
            "binaries": provenance, "actual_stages": stages, "commands": run.results,
        }, indent=2) + "\n", encoding="utf-8")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path,
                        default=ROOT / ".state" / ("daemon-" + uuid.uuid4().hex))
    parser.add_argument("--cleanup", action="store_true",
                        help="remove only containers belonging to a retained invocation identity")
    args = parser.parse_args()
    if args.cleanup:
        cleanup_evidence(args.evidence)
        return 0
    def cancel(number, _frame):
        raise Cancelled(number)
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        return bool(qualify(args.evidence))
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


if __name__ == "__main__":
    raise SystemExit(main())
