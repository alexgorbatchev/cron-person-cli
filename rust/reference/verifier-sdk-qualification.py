"""Genuine, staged SDK qualification of the complete native release verifier."""
import argparse
from contextlib import contextmanager
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import shutil
import signal
import sys
import tempfile
import tomllib


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


MANAGED = module("verifier_sdk_managed", "managed-dashboard-qualification.py")
VERIFIER = module("verifier_sdk_native", "verifier-qualification.py")
FIXTURE = module("verifier_sdk_fixture", "verifier-sdk-fixture.py")
COVERAGE = module("verifier_sdk_coverage", "replay-tool-coverage.py")
ROOT, CRATE, REPLAY = VERIFIER.ROOT, VERIFIER.CRATE, VERIFIER.REPLAY
UNIT = "rust/reference/verifier-sdk/scenario.go"
LIMITS = {
    "scope": "Linux x64, all 583 verifier envelopes through genuine SDK process fixtures plus one adapter error",
    "performance": "Scenario includes fresh processes and real fixtures; no application speed claim",
    "source": "entire first-party verifier/timezone Cargo closure plus SDK fixture source is counted",
    "other_acceptance": "six-host verifier behavior and production coverage are separately qualified; actual twelve archives and final application lift remain separate",
    "activation": "staged only; original recordings, installed tool and default recipes are preserved",
}
DEPENDENCIES = {
    "encoding/json": (("scanner.go", "decode.go", "stream.go"),
                      "Source-derived byte scanner, schema projection and diagnostic behavior in json_wire.rs and api_json.rs."),
    "gopkg.in/yaml.v3": (("decode.go", "resolve.go"),
                        "Source-derived YAML scalar, merge, alias and schema diagnostics in config_yaml.rs and config_yaml/."),
    "time": (("zoneinfo.go", "zoneinfo_read.go", "zoneinfo_unix.go", "format.go", "format_rfc3339.go"),
             "Source-derived timezone lookup/Local initialization in go-timezone-rs and timestamp parsing in timestamp.rs."),
}


def cases():
    rows = (REPLAY.cases() + REPLAY.review_module().cases(vars(REPLAY))
            + REPLAY.yaml_module().cases() + REPLAY.review_module().network_cases(vars(REPLAY))
            + REPLAY.gzip_module().cases() + REPLAY.gzip_module().window_cases()
            + REPLAY.yaml_module().review_cases() + REPLAY.yaml_module().numeric_cases())
    if len(rows) != 583 or len({row["id"] for row in rows}) != 583:
        raise ValueError("expected all 583 distinct frozen verifier envelopes")
    return rows


def input_rows(corpus):
    return [{"fn": "Scenario", "args": [json.dumps(case, ensure_ascii=True, sort_keys=True,
                                                   separators=(",", ":"))]} for case in corpus] + [{"fn": "Scenario", "args": [""]}]


def configure_manifest(text, production, production_path):
    """Keep SDK-generated bindings, adding the exact native probe dependencies."""
    if "[dev-dependencies]" in text or text.count("[dependencies]\n") != 1:
        raise ValueError("generated SDK dependency tables differ from the reviewed generator")
    prefix, rest = text.split("[dependencies]\n", 1)
    boundary = re.search(r"^\[", rest, re.MULTILINE)
    dependencies, suffix = (rest[:boundary.start()], rest[boundary.start():]) if boundary else (rest, "")
    for name in ("base64", "serde", "serde_json", "tempfile"):
        assignment = re.findall(r"^" + name + r"\s*=.*$", production, re.MULTILINE)
        if len(assignment) != 1:
            raise ValueError(f"qualified native probe dependency is ambiguous: {name}")
        pattern = re.compile(r"^" + name + r"\s*=.*$", re.MULTILINE)
        if len(pattern.findall(dependencies)) > 1:
            raise ValueError("duplicate generated dependency")
        dependencies = pattern.sub(lambda _match: assignment[0], dependencies) if pattern.search(dependencies) else dependencies + assignment[0] + "\n"
    result = prefix + "[dependencies]\n" + dependencies + suffix
    result += ('\n[dev-dependencies]\ncron-person-verify-release = { path = '
               + json.dumps(str(production_path)) + ', default-features = false, features = ["characterization"] }\n')
    tomllib.loads(result)
    return result


def attributed_example(output, manifest):
    matches = []
    for line in output.split(b"\n"):
        if not line.startswith(b"{"):
            continue
        event = json.loads(line)
        if (event.get("reason") == "compiler-artifact" and event.get("executable")
                and event.get("target", {}).get("name") == "verifier-sdk-native"):
            original = Path(event["executable"])
            path = original.resolve(strict=True)
            if (Path(event["manifest_path"]).resolve() != manifest.resolve()
                    or event["target"]["kind"] != ["example"] or original.is_symlink()
                    or not original.is_absolute() or not path.is_file()):
                raise ValueError("native SDK fixture lacks actual Cargo example attribution")
            matches.append(path)
    if len(matches) != 1:
        raise ValueError("Cargo did not report exactly one native SDK example")
    return matches[0]


def source_inventory(packages, go_version):
    """Select only the explicit, licensed implementations actually called by Go."""
    by_import = {package["ImportPath"]: package for package in packages}
    target = {"goos": "linux", "goarch": "amd64"}
    dependencies = []
    for imported, (names, rationale) in DEPENDENCIES.items():
        package = by_import[imported]
        if package.get("Standard") is True:
            owner = {"kind": "standard", "go_version": go_version}
        else:
            data = package["Module"]
            owner = {"kind": "module", **{key: data[key.title()] for key in ("path", "version", "sum")}}
            if owner != {"kind": "module", "path": "gopkg.in/yaml.v3", "version": "v3.0.1",
                         "sum": "h1:fxVm/GzAzEWqLHuvctI91KS9hhNmmWOoWu0XTYJS7CA="}:
                raise ValueError("YAML source owner differs from the reviewed pin")
        for name in names:
            if name not in package.get("GoFiles", []):
                raise ValueError(f"credited original source is inactive: {imported}/{name}")
            path = Path(package["Dir"]) / name
            if path.is_symlink() or not path.is_file():
                raise ValueError("credited source must be an ordinary selected file")
            dependencies.append({"import": imported, "file": name,
                "fingerprint": MANAGED.source_fingerprint(path), "owner": owner,
                "adapter_exports": ["Scenario"], "rationale": rationale, "targets": [target]})
    return {"schema": "rust-anything/source-attribution@3", "adapter_unit": UNIT,
        "targets": [target], "reference": {"kind": "go-main-subprocess",
            "package": "scripts/verify-release", "executable_env": "VERIFIER_GO_REFERENCE",
            "cgo_enabled": False, "probe": {"main_source": "scripts/verify-release/main.go",
                "adapter_source": "rust/verify-release-rs/reference/adapter.go.txt",
                "adapter_fingerprint": MANAGED.source_fingerprint(CRATE / "reference/adapter.go.txt")}},
        "files": [{"path": "scripts/verify-release/" + name,
                   "fingerprint": MANAGED.source_fingerprint(ROOT / "scripts/verify-release" / name),
                   "adapter_exports": ["Scenario"],
                   "rationale": "The actual private Go probe invokes this unchanged release-verifier implementation."}
                  for name in ("main.go", "native.go")], "dependencies": dependencies}


def benchmark_audit(stage, evidence, corpus, recorded, output):
    """The generated timer discards call errors, so verify every actual fixture."""
    wrapper = (stage / "go/verifiersdk.go").read_text()
    if (len(re.findall(r"var stack \[256\]byte", wrapper)) != 1
            or wrapper.count("C.rust_anything_t_Scenario(") != 2
            or "if status == 2 {" not in wrapper
            or "buf = make([]byte, int(n))" not in wrapper
            or "return string(buf[:n]), nil" not in wrapper):
        raise ValueError("benchmark generated wrapper differs from its reviewed single buffer retry")
    timings = {}
    for kind, name in (("go", "original"), ("rust", "rust")):
        value = json.loads((stage / ".rust-anything" / f"bench-{name}.json").read_text())
        if (set(value) != {"Scenario"} or value["Scenario"].get("cases") != len(recorded)
                or type(value["Scenario"].get("ns")) not in (int, float)
                or not math.isfinite(value["Scenario"]["ns"]) or value["Scenario"]["ns"] <= 0):
            raise ValueError("benchmark omitted actual Scenario cases or valid timings")
        timings[kind] = value["Scenario"]["ns"]
    rows = json.loads(output)
    if (len(rows) != 1 or rows[0].get("fn") != "Scenario" or rows[0].get("cases") != len(recorded)
            or rows[0].get("original_ns") != timings["go"] or rows[0].get("rust_ns") != timings["rust"]
            or not math.isclose(rows[0].get("speedup", 0), timings["go"] / timings["rust"], rel_tol=1e-12)):
        raise ValueError("benchmark summary differs from actual driver timing files")
    expected = {case["id"]: (case, row["ok"]) for case, row in zip(corpus, recorded[:-1], strict=True)}
    counts = {kind: dict.fromkeys(expected, 0) for kind in timings}
    for directory in evidence.iterdir():
        kind = directory.name.split("-", 1)[0]
        if kind not in counts or not directory.is_dir() or directory.is_symlink():
            raise ValueError("benchmark fixture evidence has an unknown owner")
        case = json.loads((directory / "case.json").read_text())
        if case.get("id") not in expected or case != expected[case["id"]][0]:
            raise ValueError("benchmark invoked an unrecorded fixture")
        canonical = (directory / "canonical.json").read_text().rstrip("\n")
        raw = json.loads((directory / "observation.json").read_text())
        if canonical != FIXTURE.canonical_observation(case, raw) or canonical != expected[case["id"]][1]:
            raise ValueError("benchmark fixture failed or differs from its genuine recording")
        counts[kind][case["id"]] += 1
    passes = {}
    for kind, actual in counts.items():
        # The generated typed cgo wrapper starts with 256 output bytes and
        # reexecutes the Rust export once when its string does not fit. Count
        # those real fixture calls without mistaking them for missing passes.
        multiplicities = {name: 1 + int(kind == "rust" and len(row[1].encode("utf-8")) > 256)
                          for name, row in expected.items()}
        if any(actual[name] % count for name, count in multiplicities.items()):
            raise ValueError("benchmark fixture count does not match the generated output-buffer retry")
        totals = {actual[name] // count for name, count in multiplicities.items()}
        if len(totals) != 1 or next(iter(totals), 0) < 2:
            raise ValueError("benchmark lacks complete successful warmup and timed fixture passes")
        passes[kind] = next(iter(totals))
    return {"timing": rows[0], "successful_fixture_passes": passes,
            "actual_fixture_calls": {kind: sum(actual.values()) for kind, actual in counts.items()},
            "product_fixtures": len(corpus), "adapter_error_cases": 1,
            "limits": "Every product call completed with its recorded canonical observation. Rust strings exceeding the generated wrapper's 256-byte buffer execute twice per SDK call. The separate empty adapter error has no native fixture; its invocation is counted by the generated driver."}


class Qualification(MANAGED.Qualification):
    def __init__(self, evidence, tool):
        self.run = VERIFIER.Run(evidence, "linux/amd64")
        self.tool, self.tool_valid = tool.resolve(strict=True), False
        self.failures, self.phases = [], []

    def source_identity(self):
        identity = super().source_identity()
        identity.update(VERIFIER.source_identity())
        for name in (".github/workflows/rust-migration.yml",
                     ".github/workflows/rust-verifier-sdk-qualification.yml"):
            identity[name] = VERIFIER.digest(ROOT / name)
        return identity

    def retain_generated(self, stage):
        text_suffixes = {".rs", ".go", ".mod", ".sum", ".toml", ".lock", ".json", ".jsonl", ".txt", ".log", ".h"}
        for directory, children, files in os.walk(stage, followlinks=False):
            children[:] = [name for name in children if name not in {"target", ".git"}
                           and not (Path(directory) / name).is_symlink()]
            for name in files:
                source = Path(directory) / name
                if source.is_symlink() or source.suffix not in text_suffixes or not source.is_file():
                    continue
                destination = self.run.state / "generated" / source.relative_to(stage)
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, destination)

    @contextmanager
    def staging(self):
        stage = Path(tempfile.mkdtemp(prefix="verifier-sdk-", dir=ROOT / "rust"))
        scratch, completed, text_retained = None, False, False
        try:
            scratch = Path(tempfile.mkdtemp(prefix="verifier-sdk-controls-", dir=ROOT / ".tmp"))
            yield stage, scratch
            completed = True
        finally:
            try:
                self.retain_generated(stage)
                text_retained = True
            finally:
                remove = completed and text_retained and not self.failures
                paths = [path for path in (stage, scratch) if path is not None]
                try:
                    if remove:
                        for path in paths:
                            shutil.rmtree(path)
                finally:
                    self.write("staging-cleanup.json", {
                        "all_checks_completed": completed, "text_evidence_retained": text_retained,
                        "paths": [{"path": str(path), "retained": path.exists()} for path in paths],
                        "policy": "Remove only after complete successful qualification. Any failure conservatively retains invocation directories, including binaries, until process shutdown can be verified before cleanup."})

    def record_inputs(self, stage, supplied, label, inputs):
        completed = False
        try:
            self.command(label, [self.tool, "record", stage, "--count", "0", "--inputs", inputs])
            completed = True
        finally:
            for name in ("cases.jsonl", "recorded-from.json"):
                source = stage / name
                if source.is_file():
                    shutil.copyfile(source, self.run.state / (label + "-" + name))
            self.write(label + "-status.json", {"completed": completed,
                "limits": "Retained files can be partial/stale after command failure; only complete successful recordings are accepted."})
        self.receipt(stage, "recorded-from.json", label + "-recorded-from.json")
        return MANAGED.observations(self.run.state / (label + "-cases.jsonl"), supplied)

    def prepare(self, stage, supplied):
        self.command("generate-bridge", [self.tool, "bridge", ROOT, UNIT,
                     "--out", stage, "--name", "verifier-sdk-rs"])
        self.write("generated-bridge.json", json.loads((stage / "rust-anything.json").read_text()))
        shutil.copyfile(ROOT / "rust/reference/verifier-sdk-port.rs.txt", stage / "src/port.rs")
        manifest = stage / "Cargo.toml"
        manifest.write_text(configure_manifest(manifest.read_text(), (CRATE / "Cargo.toml").read_text(), CRATE))
        example = stage / "examples/verifier-sdk-native.rs"
        example.parent.mkdir()
        shutil.copyfile(CRATE / "src/probe.rs", example)
        if example.read_bytes() != (CRATE / "src/probe.rs").read_bytes():
            raise ValueError("native fixture must remain the exact qualified probe source")
        # Resolve once on this host, then all SDK/native consumers are locked and offline.
        online = dict(self.run.env, CARGO_NET_OFFLINE="false")
        self.command("sdk-resolve-lockfile", ["cargo", "generate-lockfile", "--manifest-path", manifest], env=online)
        self.command("sdk-fetch", ["cargo", "fetch", "--locked", "--manifest-path", manifest], env=online)
        shutil.copyfile(stage / "Cargo.lock", self.run.state / "sdk-Cargo.lock")
        self.command("sdk-format", ["cargo", "fmt", "--manifest-path", manifest])
        output = self.command("sdk-native-example", ["cargo", "build", "--manifest-path", manifest,
                              "--locked", "--offline", "--example", "verifier-sdk-native", "--message-format=json"])
        binary = attributed_example(output, manifest)
        self.run.env.update(VERIFIER_SDK_RUST_PROBE=str(binary),
                            VERIFIER_SDK_RUST_PROBE_SHA256=VERIFIER.digest(binary))
        self.write("native-example.json", {"path": str(binary), "sha256": VERIFIER.digest(binary),
                    "probe_source_sha256": VERIFIER.digest(example),
                    "production_manifest": str(VERIFIER.MANIFEST)})
        selected = list(MANAGED.BASE.json_stream(self.command("selected-original-packages",
                        ["go", "list", "-deps", "-json", "./scripts/verify-release"],
                        env=dict(self.run.env, CGO_ENABLED="0"))))
        inventory = source_inventory(selected, self.timezone["GOVERSION"])
        VERIFIER.write_json(stage / "source-attribution.json", inventory)
        self.write("source-attribution.json", inventory)
        self.write("selected-original-packages.json", selected)
        inputs = self.run.state / "sdk-inputs.jsonl"
        inputs.write_text("".join(json.dumps(row, ensure_ascii=True) + "\n" for row in supplied))
        return inputs

    def ordinary(self, scratch, corpus, supplied):
        directory = scratch / "ordinary-go"
        directory.mkdir()
        run = VERIFIER.Run(self.run.state / "ordinary-build", "linux/amd64")
        run.env = dict(self.run.env, CGO_ENABLED="1")
        effective = json.loads(run.command("ordinary-go-environment", ["go", "env", "-json", "CGO_ENABLED"]))
        VERIFIER.write_json(run.state / "effective-go-environment.json", effective)
        if effective != {"CGO_ENABLED": "1"}:
            raise ValueError("ordinary Go control requires effective CGO_ENABLED=1")
        build = REPLAY.build_go(directory, run=run, fresh=True)
        build["receipt"].update(effective_environment=effective, force_rebuild=True)
        self.write("ordinary-go.json", build["receipt"])
        if re.search(r"(?m)^\s*build\s+CGO_ENABLED=1\s*$", build["receipt"]["buildinfo"]) is None:
            raise ValueError("ordinary Go linked build information does not confirm CGO_ENABLED=1")
        rows = []
        raw = self.run.state / "ordinary-observations"
        raw.mkdir()
        for index, (case, supplied_row) in enumerate(zip(corpus, supplied, strict=True)):
            observed = REPLAY.invoke([build["binary"]], [case], evidence=raw / str(index),
                                     base_environment=build["environment"])
            if len(observed) != 1:
                raise ValueError("ordinary Go returned an incomplete observation")
            rows.append(dict(supplied_row, ok=FIXTURE.canonical_observation(case, observed[0])))
            with (self.run.state / "ordinary-cases.jsonl").open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(rows[-1], ensure_ascii=True) + "\n")
        return rows

    def shadow(self, stage, scratch, supplied, recorded, inputs):
        self.command("generate-shadow", [self.tool, "shadow", stage])
        directory = scratch / "shadow-consumer"
        directory.mkdir()
        for name in ("go.mod", "go.sum"):
            shutil.copyfile(ROOT / name, directory / name)
        self.command("shadow-module", ["go", "-C", directory, "mod", "edit", "-module", "example.org/verifier-shadow",
            "-require", "github.com/alexgorbatchev/cron-person-cli@v0.0.0",
            "-replace", f"github.com/alexgorbatchev/cron-person-cli={ROOT}",
            "-require", "rust-anything.local/verifier_sdk_rs@v0.0.0",
            "-replace", f"rust-anything.local/verifier_sdk_rs={stage / 'go'}"])
        template = (ROOT / "rust/reference/managed-dashboard-shadow.go.txt").read_text()
        (directory / "main.go").write_text(template.replace("dashboard_rs", "verifier_sdk_rs"))
        binary = directory / "shadow-consumer"
        self.command("shadow-build", ["go", "-C", directory, "build", "-mod=readonly", "-o", binary, "."], timeout=600)
        for mode in ("old", "shadow", "new"):
            output = self.run.state / (mode + "-cases.jsonl")
            stats = self.run.state / (mode + "-counts.json")
            environment = dict(self.run.env, RUST_ANYTHING_MODE=mode, DASHBOARD_SHADOW_REPORT=str(stats))
            self.managed(mode + "-replay", stage, binary, inputs, output, env=environment)
            self.receipt(stage, "managed-reference-run.json", mode + "-reference-receipt.json")
            MANAGED.equal_observations(recorded, MANAGED.observations(output, supplied))
            if json.loads(stats.read_text()) != {"calls": len(supplied) if mode == "shadow" else 0, "mismatches": 0}:
                raise ValueError(f"{mode}: actual shadow counters differ")

    def coverage(self, stage):
        run = VERIFIER.Run(self.run.state / "adapter-coverage", "linux/amd64")
        run.env = dict(self.run.env)
        source = stage / "src/port.rs"
        before = VERIFIER.digest(source)
        limits = {"scope": "Complete handwritten SDK process adapter in src/port.rs",
                  "threshold": {"lines": 90, "functions": 90},
                  "other_source": "The full export retains generated SDK mappings. The separately executed production verifier and timezone library are not instrumented by this adapter run; their package coverage is separately qualified."}

        class Exporter(COVERAGE.Exporter):
            coverage_scope = limits["scope"]
            coverage_limits = limits

        VERIFIER.write_json(run.state / "coverage-source-scope.json", {
            "source": str(source.relative_to(ROOT)), "sha256": before, "limits": limits})
        try:
            with COVERAGE.LINUX.coverage_profile_directory(run.state, ROOT / ".tmp") as profiles:
                environment = COVERAGE.instrumented_environment(run.env, stage, profiles)
                try:
                    run.attempt("adapter-tests", lambda: run.command("adapter-tests", ["cargo", "test",
                        "--manifest-path", stage / "Cargo.toml", "--locked", "--offline", "--lib",
                        "--message-format=json", "--no-fail-fast"], timeout=900, env=environment))
                    output = run.state / "adapter-tests.stdout.log"
                    objects = COVERAGE.executable_objects(output.read_bytes(), stage / "Cargo.toml") if output.is_file() else {}
                    run.attempt("adapter-coverage", lambda: Exporter(run).export(profiles, objects, [source]))
                finally:
                    COVERAGE.ACCOUNTING.retain_profiles(run.state, profiles)
            if before != VERIFIER.digest(source):
                raise ValueError("coverage changed the SDK adapter source")
            if run.failures:
                raise ValueError(f"SDK adapter coverage failed: {run.failures}")
        except BaseException as error:
            if not run.failures:
                run.failures.append({"name": "adapter-coverage", "error": str(error)})
            raise
        finally:
            self.write("adapter-coverage-result.json", {"passed": not run.failures,
                "failures": run.failures, "limits": limits, "commands": run.results})

    def benchmark(self, stage, corpus, recorded):
        evidence = self.run.state / "benchmark-fixtures"
        evidence.mkdir()
        output = self.command("fixture-benchmark", [self.tool, "bench", stage, "--min-ms", "200", "--json"],
                              # Hosted Go/Rust passes took 335/481 seconds;
                              # warmup, timing and FFI retries need the full workload.
                              timeout=2400, env=dict(self.run.env, VERIFIER_SDK_EVIDENCE=str(evidence)))
        self.write("benchmark-audit.json", benchmark_audit(stage, evidence, corpus, recorded, output))

    def qualify(self):
        try:
            if VERIFIER.native_target() != "linux/amd64":
                raise ValueError("SDK qualification requires native Linux x64")
            self.run.identity()
            self.tool_identity()
            before = self.source_identity()
            self.write("source-before.json", before)
            self.timezone = VERIFIER.HISTORY.capture(self.command, self.run.env)
            self.write("timezone-build.json", self.timezone)
            corpus = cases()
            supplied = input_rows(corpus)
            self.write("input-envelopes.json", corpus)
            raw = self.run.state / "fixture-observations"
            raw.mkdir()
            self.run.env.update(VERIFIER_SDK_FIXTURE=str(ROOT / "rust/reference/verifier-sdk-fixture.py"),
                                VERIFIER_SDK_EVIDENCE=str(raw), CGO_ENABLED="1",
                                # The real TLS handshake fixture has a 12-second
                                # deadline, above the SDK's 10-second default.
                                RUST_ANYTHING_CASE_TIMEOUT="30")
            (ROOT / ".tmp").mkdir(exist_ok=True)
            with self.staging() as (stage, scratch):
                inputs = self.prepare(stage, supplied)
                first = self.record_inputs(stage, supplied, "original-one", inputs)
                second = self.record_inputs(stage, supplied, "original-two", inputs)
                MANAGED.equal_observations(first, second)
                if (self.run.state / "original-one-cases.jsonl").read_bytes() != (self.run.state / "original-two-cases.jsonl").read_bytes():
                    raise ValueError("canonical SDK recordings are not byte-identical; raw originals are retained")
                MANAGED.equal_observations(first[:-1], self.ordinary(scratch, corpus, supplied[:-1]))
                self.command("bridge-build", [self.tool, "build", stage])
                diff = json.loads(self.command("bridge-diff", [self.tool, "diff", stage, "--json"]))
                self.write("bridge-diff.json", diff)
                if diff.get("total") != len(supplied) or diff.get("passed") != len(supplied) or diff.get("failed") != 0 or diff.get("accepted", 0):
                    raise ValueError("SDK bridge did not match all 583 complete observations plus the adapter error")
                self.check("bridge-gate", lambda: self.gate(stage))
                self.check("generated-shadow", lambda: self.shadow(stage, scratch, supplied, first, inputs))
                self.check("adapter-coverage", lambda: self.coverage(stage))
                self.check("fixture-benchmark", lambda: self.benchmark(stage, corpus, first))
                self.check("benchmark-receipt", lambda: self.receipt(stage, "managed-reference-bench.json",
                                                                  "benchmark-reference-receipt.json"))
                if before != self.source_identity():
                    raise ValueError("published source or frozen inputs changed during SDK qualification")
                self.command("published-source-clean", ["git", "diff", "--exit-code"])
        except BaseException as error:
            self.failures.append({"name": "verifier-sdk", "type": type(error).__name__, "error": str(error)})
        finally:
            self.write("verifier-sdk-result.json", {"passed": not self.failures, "failures": self.failures,
                "phases": self.phases, "commands": self.run.results, "limits": LIMITS})
        return self.failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    args = parser.parse_args()
    for name in ("SIGTERM", "SIGINT"):
        signal.signal(getattr(signal, name), FIXTURE.cancelled)
    qualification = Qualification(args.evidence, args.tool)
    raise SystemExit(bool(qualification.qualify()))
