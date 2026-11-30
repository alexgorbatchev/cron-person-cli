"""Qualify a staged managed dashboard reference against ordinary Go on Linux.

The published SDK recordings and installed replay tool stay untouched. Every
comparison uses the actual dashboard executable or generated FFI/shadow route.
"""
import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def load_dashboard():
    path = Path(__file__).with_name("dashboard-qualification.py")
    spec = importlib.util.spec_from_file_location("managed_dashboard_base", path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


BASE = load_dashboard()
ROOT = BASE.ROOT
CRATE = ROOT / "rust/dashboard-rs"
INPUTS = ROOT / "rust/reference/dashboard-native-inputs.jsonl"
MANAGED_PATCH_SHA256 = "93faafb73584e5eac9fe7b89ce9e5d116b2838f63cb935948c74010757cb3603"
CASES = 140
LIMITS = {
    "scope": "Linux managed pure-Go dashboard reference and unchanged native Rust dashboard",
    "native_sdk": "not claimed: managed cgo-enabled builds remain rejected",
    "other_hosts": "not qualified by this Linux run",
    "activation": "not performed: staged recordings, installed tool and application defaults remain separate",
}
BASE.LIMITS = LIMITS


def jsonl(path):
    # Unicode line/paragraph separators are valid inside JSON strings.
    return [json.loads(line) for line in path.read_bytes().split(b"\n") if line.strip()]


def inputs():
    rows = jsonl(INPUTS)
    if len(rows) != CASES or any(set(row) != {"fn", "args"} or row["fn"] != "Scenario"
                               or not isinstance(row["args"], list) or len(row["args"]) != 1
                               or not isinstance(row["args"][0], str) for row in rows):
        raise ValueError("expected all 140 original Scenario inputs, without expected outputs")
    return rows


def observations(path, expected):
    rows = jsonl(path)
    if len(rows) != len(expected):
        raise ValueError(f"incomplete original replies: {len(rows)}/{len(expected)}")
    for index, (row, supplied) in enumerate(zip(rows, expected)):
        if {key: row.get(key) for key in ("fn", "args")} != supplied:
            raise ValueError(f"reply {index} changed or reordered an input")
        outcomes = set(row) - {"fn", "args"}
        if outcomes not in ({"ok"}, {"error"}) or not isinstance(row[next(iter(outcomes))], str):
            raise ValueError(f"reply {index} omitted an outcome or returned an unsupported result")
    return rows


def equal_observations(expected, actual):
    if expected != actual:
        differences = [index for index, pair in enumerate(zip(expected, actual)) if pair[0] != pair[1]]
        raise ValueError(f"exact dashboard comparison differs at {differences[:20]}; no waiver applied")


def source_fingerprint(path):
    value = 0xcbf29ce484222325
    for byte in path.read_bytes():
        value = ((value ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"{value:016x}"


class Qualification(BASE.Qualification):
    def command(self, name, argv, timeout=900, env=None):
        try:
            return super().command(name, argv, timeout=timeout, env=env)
        except Exception as error:
            failure = {"name": name, "argv": [str(value) for value in argv],
                       "type": type(error).__name__, "error": str(error)}
            if isinstance(error, subprocess.TimeoutExpired):
                failure["timeout"] = error.timeout
                # Run owns termination and reaping; export its partial streams
                # before the enclosing stage is removed.
                for suffix, value in (("stdout", error.output), ("stderr", error.stderr)):
                    (self.run.state / f"{name}-timeout-{suffix}.log").write_bytes(value or b"")
            self.write(name + "-command-failure.json", failure)
            raise

    def tool_identity(self):
        super().tool_identity()
        self.tool_valid = False
        directory = self.tool.parent
        packaged = ROOT / "rust/tooling/managed-reference.patch"
        if BASE.digest(packaged) != MANAGED_PATCH_SHA256 or BASE.digest(directory / packaged.name) != MANAGED_PATCH_SHA256:
            raise ValueError("managed replay tool patch identity differs")
        manifest = json.loads((directory / "managed-reference-manifest.json").read_text())
        if manifest != json.loads(packaged.with_name("managed-reference-manifest.json").read_text()):
            raise ValueError("managed replay tool source manifest differs")
        self.write("managed-tool.json", {"patch_sha256": MANAGED_PATCH_SHA256, "manifest": manifest})
        self.tool_valid = True

    def managed(self, name, stage, *argv, env=None, timeout=900):
        return self.command(name, [self.tool, "reference-run", stage, "--", *argv], timeout=timeout, env=env)

    def receipt(self, stage, filename, evidence_name):
        value = json.loads((stage / filename).read_text())
        self.write(evidence_name, value)
        # The tool validates the complete receipt; keep its actual bytes for audit.
        return value

    def record(self, stage, label, supplied):
        target = self.run.state / (label + "-cases.jsonl")
        completed = False
        try:
            self.command(label, [self.tool, "record", stage, "--count", "0", "--inputs", INPUTS])
            completed = True
        finally:
            retained = []
            for name in ("cases.jsonl", "recorded-from.json"):
                source = stage / name
                if source.is_file():
                    shutil.copyfile(source, self.run.state / (label + "-" + name))
                    retained.append(name)
            self.write(label + "-recording-status.json", {
                "command_completed": completed, "available_files": retained,
                "limits": "Available files may be partial or predate a failed command; only successful recordings are validated.",
            })
        self.receipt(stage, "recorded-from.json", label + "-recorded-from.json")
        return observations(target, supplied)

    def shadow(self, stage, scratch, supplied, recorded):
        self.command("generate-shadow", [self.tool, "shadow", stage])
        directory = scratch / "shadow-consumer"
        directory.mkdir()
        shutil.copyfile(ROOT / "go.mod", directory / "go.mod")
        shutil.copyfile(ROOT / "go.sum", directory / "go.sum")
        self.run.command("shadow-module", ["go", "mod", "edit", "-module", "example.org/dashboard-shadow",
            "-require", "github.com/alexgorbatchev/cron-person-cli@v0.0.0",
            "-replace", f"github.com/alexgorbatchev/cron-person-cli={ROOT}",
            "-require", "rust-anything.local/dashboard_rs@v0.0.0",
            "-replace", f"rust-anything.local/dashboard_rs={stage / 'go'}"], cwd=directory)
        shutil.copyfile(Path(__file__).with_name("managed-dashboard-shadow.go.txt"), directory / "main.go")
        binary = directory / "shadow-consumer"
        self.run.command("shadow-build", ["go", "build", "-mod=readonly", "-o", binary, "."],
                         cwd=directory, timeout=600)
        for mode in ("old", "shadow", "new"):
            output = self.run.state / (mode + "-cases.jsonl")
            stats = self.run.state / (mode + "-shadow-counts.json")
            environment = dict(self.run.env, RUST_ANYTHING_MODE=mode, DASHBOARD_SHADOW_REPORT=str(stats))
            self.managed(mode + "-replay", stage, binary, INPUTS, output, env=environment)
            self.receipt(stage, "managed-reference-run.json", mode + "-reference-receipt.json")
            equal_observations(recorded, observations(output, supplied))
            if json.loads(stats.read_text()) != {"calls": CASES if mode == "shadow" else 0, "mismatches": 0}:
                raise ValueError(f"{mode}: actual shadow counters differ")

    def gate(self, stage):
        gate = json.loads(self.command("bridge-gate", [self.tool, "gate", stage, "--json"], timeout=1200))
        self.write("bridge-gate.json", gate)
        if not gate.get("passed") or not gate.get("checks") or any(not item.get("passed") for item in gate["checks"]):
            raise ValueError("unchanged genuine migration gate failed")

    def native(self, stage, mode):
        manifest = stage / "Cargo.toml"
        extra = ["--no-default-features"] if mode == "plain" else []
        for verb, arguments in (("test", ["--no-fail-fast"]), ("clippy", ["--all-targets", "--", "-D", "warnings"])):
            self.command(mode + "-" + verb, ["cargo", verb, "--manifest-path", manifest, "--locked", "--offline",
                                             *extra, *arguments])
        built = self.command(mode + "-native-build", ["cargo", "build", "--manifest-path", manifest,
            "--locked", "--offline", *extra, "--lib", "--examples", "--message-format=json"])
        artifacts = BASE.LINUX.artifacts(built, manifest)
        self.replay(mode + "-rust-http", artifacts["server"])

    def qualify_stage(self, stage, scratch):
        supplied = inputs()
        self.write("input-identity.json", {"count": len(supplied), "sha256": BASE.digest(INPUTS)})
        for name in ("cases.jsonl", "recorded-from.json", "source-attribution.json"):
            shutil.copyfile(CRATE / name, self.run.state / ("preserved-" + name))
        inventory = json.loads((stage / "source-attribution.json").read_text())
        inventory["schema"] = "rust-anything/source-attribution@2"
        inventory["reference"] = {"kind": "go-main-subprocess", "package": "cmd/cron-person",
                                  "executable_env": "DASHBOARD_GO_REFERENCE", "cgo_enabled": False}
        for source in inventory["files"]:
            source["fingerprint"] = source_fingerprint(ROOT / source["path"])
        (stage / "source-attribution.json").write_text(json.dumps(inventory, indent=2) + "\n")
        self.write("staged-source-attribution.json", inventory)
        first = self.record(stage, "managed-original-one", supplied)
        second = self.record(stage, "managed-original-two", supplied)
        if (self.run.state / "managed-original-one-cases.jsonl").read_bytes() != (self.run.state / "managed-original-two-cases.jsonl").read_bytes():
            raise ValueError("two genuine managed recordings are not byte-identical")
        equal_observations(first, second)

        ordinary = self.fresh_go(scratch)
        self.replay("ordinary-go-http", ordinary)
        driver = stage / ".rust-anything/go-original/driver"
        array = scratch / "inputs.json"
        array.write_text(json.dumps(supplied))
        observed = self.run.state / "ordinary-go-cases.jsonl"
        self.command("ordinary-go-adapter", [driver, "record", array, observed],
                     env=dict(self.run.env, DASHBOARD_GO_REFERENCE=str(ordinary)))
        equal_observations(first, observations(observed, supplied))
        self.write("ordinary-managed-comparison.json", {"exact": CASES, "different": 0, "accepted": 0,
                    "ordinary_binary_sha256": BASE.digest(ordinary)})
        self.managed("managed-go-http", stage, sys.executable, "-B", Path(__file__).resolve(),
                     "--http-child", "--evidence", self.run.state / "managed-http", "--tool", self.tool)
        self.receipt(stage, "managed-reference-run.json", "managed-http-reference-receipt.json")

        self.command("bridge-build", [self.tool, "build", stage])
        result = json.loads(self.command("bridge-diff", [self.tool, "diff", stage, "--json"]))
        self.write("bridge-diff.json", result)
        if result.get("total") != CASES or result.get("passed") != CASES or result.get("failed") != 0 or result.get("accepted", 0):
            raise ValueError("genuine bridge did not match all 140 cases exactly")
        self.check("bridge-gate", lambda: self.gate(stage))
        self.check("generated-shadow", lambda: self.shadow(stage, scratch, supplied, first))
        for mode in ("default", "plain"):
            self.check(mode + "-native", lambda mode=mode: self.native(stage, mode))
        self.check("fixture-benchmark", lambda: self.command("fixture-benchmark",
            [self.tool, "bench", stage, "--min-ms", "200", "--json"]))
        self.check("benchmark-receipt", lambda: self.receipt(stage, "managed-reference-bench.json",
                                                            "benchmark-reference-receipt.json"))
        self.write("benchmark-limits.json", {"scope": "Scenario fixture boundary only; no whole-app performance claim"})

    def qualify(self):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        self.run.env["CGO_ENABLED"] = "1"
        try:
            # Fail closed on identity or preservation errors before executing consumers.
            self.run.identity()
            self.tool_identity()
            before, corpus = self.source_identity(), BASE.baseline_identity()
            self.write("source-before.json", before)
            self.write("http-corpus-before.json", corpus)
            with tempfile.TemporaryDirectory(prefix="managed-dashboard-stage-", dir=ROOT / "rust") as directory:
                stage = Path(directory)
                shutil.copytree(CRATE, stage, dirs_exist_ok=True,
                                ignore=shutil.ignore_patterns("target", ".rust-anything", "__pycache__"))
                with tempfile.TemporaryDirectory(prefix="managed-dashboard-controls-", dir=ROOT / ".tmp") as scratch:
                    self.qualify_stage(stage, Path(scratch))
            if before != self.source_identity() or corpus != BASE.baseline_identity():
                raise ValueError("published source or original HTTP corpus changed during qualification")
            self.command("published-source-clean", ["git", "diff", "--exit-code"])
        except Exception as error:  # noqa: BLE001 -- Retain every failure and return a failing qualification status.
            self.failures.append({"name": "managed-dashboard", "type": type(error).__name__, "error": str(error)})
        finally:
            self.write("managed-dashboard-result.json", {"passed": not self.failures, "failures": self.failures,
                        "phases": self.phases, "commands": self.run.results, "limits": LIMITS})
        return self.failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    parser.add_argument("--http-child", action="store_true")
    args = parser.parse_args()
    qualification = Qualification(args.evidence, args.tool)
    if args.http_child:
        qualification.tool_identity()
        qualification.replay("managed-go-http", Path(os.environ["DASHBOARD_GO_REFERENCE"]))
        failures = []
    else:
        failures = qualification.qualify()
    for failure in failures:
        print(f"{failure['name']}: {failure['error']}")
    raise SystemExit(bool(failures))
