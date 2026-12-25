"""Replay the unchanged CLI corpus with an attributed tool and owned scratch."""

import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import tempfile


ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "rust/app-cases"
CASES = 556
TOOL_REVISION = "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b"
PATCH_SHA256 = "369f02623187f49d6fc5e5cb15415f79b43a1379e8d10c844111d012af1a60eb"


def identity(directory):
    def digest(path):
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return {str(path.relative_to(directory)): digest(path)
            for path in directory.rglob("*") if path.is_file() and path.name != "replay-report.md"}


def validate_result(result, native):
    if result.get("total") != CASES:
        raise ValueError("CLI replay did not execute the complete 556-case corpus")
    if native:
        if (result.get("success") is not True or result.get("unexpected") != [] or result.get("staleApprovals") != []
                or result.get("exact", -1) + result.get("accepted", -1) != CASES):
            raise ValueError("CLI replay has unexpected differences or stale approvals")
        if "fallback" not in result or result["fallback"] is not None:
            raise ValueError("standalone CLI replay must retain the absent runtime fallback report")
    elif result.get("passed") != CASES or result.get("skipped") != 0 or result.get("failures") != []:
        raise ValueError("fresh Go no longer matches the recorded CLI corpus")


def standalone_environment(environment, directory):
    result = dict(environment,
        CRON_PERSON_GO_REFERENCE=str(directory / "absent-runtime-go-reference"),
        RUST_ANYTHING_FALLBACK_LOG=str(directory / "runtime-fallback.log"))
    validate_standalone_environment(result)
    return result


def validate_standalone_environment(environment):
    missing = Path(environment["CRON_PERSON_GO_REFERENCE"])
    if missing.exists() or missing.is_symlink():
        raise ValueError("standalone runtime Go reference must remain absent")
    try:
        output = Path(environment["RUST_ANYTHING_FALLBACK_LOG"]).read_bytes()
    except FileNotFoundError:
        return
    if output:
        raise ValueError("standalone consumer reported runtime Go fallback bytes")


class ApplicationReplay:
    def __init__(self, run, tool):
        self.run = run
        self.tool = tool.resolve()
        self.verified = False

    def tool_identity(self):
        directory = self.tool.parent
        data = identity(directory)
        if ((directory / "upstream-revision.txt").read_text().strip() != TOOL_REVISION
                or data["applied.patch"] != PATCH_SHA256
                or (directory / "SHA256SUMS").read_text().split() != [data[self.tool.name], "rust-anything"]):
            raise ValueError("CLI replay tool provenance or checksum differs")
        version = self.run.command("replay-tool-version", [self.tool, "--version"]).decode().strip()
        (self.run.state / "replay-tool.json").write_text(json.dumps({
            "sha256": data[self.tool.name], "version": version,
            "upstream_revision": TOOL_REVISION, "patch_sha256": PATCH_SHA256}, indent=2) + "\n")
        self.verified = True

    def replay(self, name, executable, native=False):
        if not self.verified:
            raise ValueError("CLI replay tool identity was not verified")
        original = identity(BASELINE)
        manifest = json.loads((BASELINE / "rust-anything.json").read_text())
        recorded = manifest["recorded"]
        if len(recorded) != CASES or len(set(recorded)) != CASES:
            raise ValueError("CLI corpus inventory changed")
        # Missing-configuration cases must not inherit a .cronrc from the checkout.
        with tempfile.TemporaryDirectory(prefix="application-cli-replay-") as directory:
            project = Path(directory)
            copied = project / "rust/app-cases"
            shutil.copytree(BASELINE, copied)
            script = "cli-rust-run.mjs" if native else "cli-run.mjs"
            build = shlex.join(["bun", str(ROOT / "rust/reference" / script), str(executable)])
            # Initial examples and generated traps inherited AGENT=1 when recorded;
            # explicit per-case environment still selects human-mode observations.
            environment = dict(self.run.env, AGENT="1",
                               PATH=str(self.tool.parent) + os.pathsep + self.run.env["PATH"])
            if native:
                environment = standalone_environment(environment, project)
            argv = (["bun", ROOT / "rust/reference/cli-acceptance.mjs"] if native else
                    [self.tool, "app", "replay", ".", "--json"])
            try:
                output = self.run.command(name, [*argv, "--build", build], cwd=project,
                                          env=environment, timeout=600)
                result = json.loads(output)
                validate_result(result, native)
            finally:
                log = self.run.state / (name + ".log")
                if log.exists():
                    (self.run.state / (name + "-result.json")).write_bytes(
                        log.read_bytes().split(b"\n--- stderr ---\n", 1)[0])
                report = copied / "replay-report.md"
                if report.exists():
                    shutil.copyfile(report, self.run.state / (name + "-report.md"))
                if original != identity(copied) or original != identity(BASELINE):
                    raise ValueError("CLI replay changed its original corpus")
                if native:
                    validate_standalone_environment(environment)
