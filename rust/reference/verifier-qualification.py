"""Opt-in native qualification of the standalone published-release verifier.

Only dependency preparation uses the network. Keep both genuine Go originals,
every native reply and every failure; this controller grants no known differences.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import sys
import time
from types import SimpleNamespace


ROOT = Path(__file__).resolve().parents[2]
CRATE = ROOT / "rust/verify-release-rs"
MANIFEST = CRATE / "Cargo.toml"
TARGETS = {
    "linux/amd64": ("x86_64-unknown-linux-gnu", "X64"),
    "linux/arm64": ("aarch64-unknown-linux-gnu", "ARM64"),
    "darwin/amd64": ("x86_64-apple-darwin", "X64"),
    "darwin/arm64": ("aarch64-apple-darwin", "ARM64"),
    "windows/amd64": ("x86_64-pc-windows-msvc", "X64"),
    "windows/arm64": ("aarch64-pc-windows-msvc", "ARM64"),
}
TOOLCHAIN = "1.100.0"
CASE_COUNT = 254 if os.name == "nt" else 256
BINARIES = frozenset(("verify-release", "verify-release-probe", "verify-release-version-fixture"))
SPEC = importlib.util.spec_from_file_location("verifier_qualification_native", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)
REPLAY_SPEC = importlib.util.spec_from_file_location("verifier_exact_replay", CRATE / "reference/qualify.py")
REPLAY = importlib.util.module_from_spec(REPLAY_SPEC)
REPLAY_SPEC.loader.exec_module(REPLAY)
HISTORY_SPEC = importlib.util.spec_from_file_location("verifier_history_build", ROOT / "rust/reference/history-build.py")
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)
LIMITS = ("Standalone verifier compile/tests/paired observations on the recorded native host only; "
          "full decoder compatibility, SDK gates, coverage, shadow/benchmark, aggregate six-host "
          "and actual twelve-archive acceptance remain separate requirements.")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


class Cancelled(BaseException):
    pass


def native_target():
    goos = {"Linux": "linux", "Darwin": "darwin", "Windows": "windows"}.get(platform.system())
    goarch = {"x86_64": "amd64", "amd64": "amd64", "aarch64": "arm64", "arm64": "arm64"}.get(
        platform.machine().lower())
    key = f"{goos}/{goarch}"
    if key not in TARGETS:
        raise ValueError("unsupported native verifier host")
    return key


class Run(NATIVE.Run):
    def __init__(self, evidence, target=None):
        target = native_target() if target is None else target
        host, runner_arch = TARGETS[target]
        goos, goarch = target.split("/")
        evidence.resolve().mkdir(parents=True, exist_ok=False)
        super().__init__(SimpleNamespace(evidence=evidence, target=host, goos=goos,
                                         goarch=goarch, runner_arch=runner_arch))
        self.platform_target = target
        self.executable_suffix = ".exe" if goos == "windows" else ""
        self.failures = []

    def terminate_replay(self, child):
        if self.args.goos == "windows":
            # Windows SIGTERM kills only the leader; taskkill must own its tree.
            self.stop(child)
        else:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass

    def attempt(self, name, operation):
        try:
            return operation()
        except Exception as error:
            self.failures.append({"name": name, "error": str(error)})
            (self.state / (name + "-failure.log")).write_text(str(error) + "\n", encoding="utf-8")
            return None

    def command(self, name, argv, timeout=300, env=None):
        """Retain partial output even when maintained process cleanup is needed."""
        started = time.monotonic()
        out, err, code, failure = b"", b"", None, None
        try:
            with self.child(argv, env=self.env if env is None else env) as child:
                try:
                    out, err = child.communicate(timeout=timeout)
                except BaseException:
                    # A replay child owns a further session. Let its signal
                    # handler unwind and reap that session before final cleanup.
                    self.terminate_replay(child)
                    try:
                        out, err = child.communicate(timeout=10)
                    except subprocess.TimeoutExpired:
                        self.stop(child)
                        out, err = child.communicate(timeout=5)
                    raise
                finally:
                    code = child.returncode
            if code:
                raise RuntimeError(f"{name}: exit {code}")
            return out
        except BaseException as error:
            failure = str(error)
            raise
        finally:
            result = {"name": name, "argv": [str(arg) for arg in argv], "cwd": str(ROOT),
                      "exit": code, "error": failure, "seconds": time.monotonic() - started}
            self.results.append(result)
            (self.state / (name + ".stdout.log")).write_bytes(out)
            (self.state / (name + ".stderr.log")).write_bytes(err)
            with (self.state / "commands.jsonl").open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(result) + "\n")

    def check(self, name, argv, timeout=300, env=None):
        return self.attempt(name, lambda: self.command(name, argv, timeout, env))


def source_identity():
    paths = [path for path in CRATE.rglob("*") if path.is_file() and path.name != "Cargo.lock"]
    paths += [ROOT / name for name in (
        "go.mod", "go.sum", "scripts/verify-release/main.go", "scripts/verify-release/native.go",
        "rust/reference/native-ci.py", "rust/reference/verifier-qualification.py",
        "rust/reference/test_verifier_qualification.py", ".github/workflows/rust-verifier-qualification.yml",
        "rust/reference/history-build.py", "rust/reference/history-timezone/go-source-identity.json")]
    paths += [ROOT / name for name in HISTORY.shared_source_identity()]
    return {path.relative_to(ROOT).as_posix(): digest(path) for path in sorted(paths)}


def compiled_binaries(output, run):
    found = {}
    for line in output.decode("utf-8").split("\n"):
        if not line:
            continue
        event = json.loads(line)
        if event.get("reason") != "compiler-artifact" or not event.get("executable"):
            continue
        target = event.get("target", {})
        name = target.get("name")
        if name not in BINARIES:
            continue
        path = Path(event["executable"]).resolve()
        if (Path(event["manifest_path"]).resolve() != MANIFEST.resolve()
                or target.get("kind") != ["bin"] or path != (run.output / (name + run.executable_suffix)).resolve()
                or name in found or not path.is_file()):
            raise RuntimeError(f"untrusted Cargo executable attribution for {name}")
        found[name] = path
    if set(found) != BINARIES:
        raise RuntimeError(f"Cargo did not prove all actual executables: {sorted(found)}")
    records = {}
    destination = run.state / "binaries"
    destination.mkdir()
    for name, path in sorted(found.items()):
        retained = destination / (name + run.executable_suffix)
        shutil.copy2(path, retained)
        records[name] = {"path": str(path), "sha256": digest(path),
                         "retained_path": str(retained), "retained_sha256": digest(retained)}
        if records[name]["sha256"] != records[name]["retained_sha256"]:
            raise RuntimeError("retained executable changed during copy")
    write_json(run.state / "binaries.json", records)
    return found


def read_records(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8").split("\n") if line]


def resolve_lock(run, cargo, online):
    """Resolve on the host once, retain both graphs, then use only locked builds."""
    lock = CRATE / "Cargo.lock"
    previous = digest(lock) if lock.is_file() else None
    if previous is not None:
        shutil.copyfile(lock, run.state / "Cargo.previous.lock")
    completed = False
    try:
        run.command("resolve-lockfile", cargo("generate-lockfile"), 600, online)
        completed = True
    finally:
        current = digest(lock) if lock.is_file() else None
        if current is not None:
            shutil.copyfile(lock, run.state / "Cargo.lock")
        write_json(run.state / "lockfile.json", {
            "sha256": current, "previous_sha256": previous, "existing": previous is not None,
            "resolution_complete": completed, "path": str(lock),
            "retained_sha256": digest(run.state / "Cargo.lock") if current is not None else None,
        })
    if current is None:
        raise RuntimeError("no lockfile was generated; compilation cannot use an unfrozen graph")
    return current


def decoder_backend(output):
    """Prove the backend whose dictionary boundaries the gzip adapter uses."""
    metadata = json.loads(output)
    graph = metadata.get("resolve") or {}
    packages = {item["id"]: item for item in metadata["packages"]}
    nodes = {item["id"]: item for item in graph.get("nodes", [])}
    root = graph.get("root")
    if root not in packages or Path(packages[root]["manifest_path"]).resolve() != MANIFEST.resolve():
        raise RuntimeError("decoder graph does not identify the actual verifier manifest")
    matches = [edge["pkg"] for edge in nodes.get(root, {}).get("deps", []) if edge["name"] == "flate2"]
    if len(matches) != 1:
        raise RuntimeError("decoder graph does not identify one direct flate2 dependency")
    package = packages[matches[0]]
    node = nodes[matches[0]]
    features = set(node["features"])
    allowed = {"default", "runtime_detection", "rust_backend", "miniz_oxide", "any_impl", "miniz-sys"}
    if (package["name"] != "flate2" or package["version"] != "1.1.11"
            or not {"rust_backend", "miniz_oxide", "any_impl"} <= features
            or features - allowed):
        raise RuntimeError("resolved flate2 version/features select an unqualified decoder backend")
    matches = [edge["pkg"] for edge in node["deps"] if edge["name"] == "miniz_oxide"]
    if len(matches) != 1:
        raise RuntimeError("decoder graph does not identify the actual miniz backend")
    backend = packages[matches[0]]
    if backend["name"] != "miniz_oxide" or backend["version"] != "0.9.1":
        raise RuntimeError("resolved miniz backend differs from the reviewed version")
    return {"flate2": package["id"], "features": sorted(features), "backend": backend["id"],
            "metadata_sha256": hashlib.sha256(output).hexdigest()}


def retain_decoder_backend(run, cargo):
    output = run.command("resolved-decoder-metadata", cargo(
        "metadata", "--locked", "--offline", "--all-features", "--format-version=1"))
    proof = decoder_backend(output)
    write_json(run.state / "decoder-backend.json", proof)
    return proof


def require_timezone_replay(directory, expected):
    """Every corpus must use the same freshly captured compiler and shared source."""
    HISTORY.validate_identity(expected)
    original = json.loads((directory / "provenance.json").read_text())
    for relative in (None, "review-boundaries", "yaml-boundaries", "network-boundaries",
                     "gzip-boundaries", "gzip-window-boundaries", "yaml-review-boundaries", "yaml-numeric-boundaries"):
        receipt = original if relative is None else json.loads(
            (directory / relative / "provenance.json").read_text())["go"]
        HISTORY.validate_identity(receipt.get("timezone_build"))
        if (receipt["timezone_build"] != expected
                or receipt.get("binary_sha256") != original.get("binary_sha256")):
            raise RuntimeError("replay Go timezone build differs between compiler capture and corpora")


def require_replay(directory, sources):
    inputs = read_records(directory / "inputs.jsonl")
    ids = [row["id"] for row in inputs]
    if len(ids) != CASE_COUNT or len(set(ids)) != CASE_COUNT:
        raise RuntimeError("replay input count or identity is incomplete")
    if inputs != REPLAY.cases():
        raise RuntimeError("replay inputs differ from the current original corpus")
    outputs = [read_records(directory / name) for name in (
        "original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in output] != ids for output in outputs):
        raise RuntimeError("replay replies are missing, repeated or reordered")
    first, second, candidate = outputs
    unstable = [case['id'] for case, old, repeated in zip(inputs, first, second, strict=True)
                if not REPLAY.equivalent(case, old, repeated)]
    differences = [case['id'] for case, old, new in zip(inputs, first, candidate, strict=True)
                   if not REPLAY.equivalent(case, old, new)]
    stability = json.loads((directory / "stability.json").read_text())
    diff = json.loads((directory / "diff.json").read_text())
    if (stability != {"cases": CASE_COUNT, "unstable": unstable, "ordering_waivers": []}
            or diff != {"cases": CASE_COUNT, "differences": differences, "unstable_originals": unstable}):
        raise RuntimeError("replay summary does not match complete observations")
    provenance = json.loads((directory / "provenance.json").read_text())
    expected = {name: sources[name] for name in (
        "scripts/verify-release/main.go", "scripts/verify-release/native.go",
        "rust/verify-release-rs/reference/adapter.go.txt")}
    if (provenance.get("sources") != expected or
            len(provenance.get("binary_sha256", "")) != 64):
        raise RuntimeError("fresh Go reference provenance is incomplete or stale")
    if unstable or differences:
        raise RuntimeError(f"strict replay: {len(unstable)} unstable originals, {len(differences)} native differences")


def require_review(directory, sources):
    """Additional cases require exact equality; no ordering exception applies."""
    inputs = read_records(directory / "inputs.jsonl")
    if inputs != REPLAY.review_module().cases(vars(REPLAY)):
        raise RuntimeError("review boundary inputs differ from the current independent corpus")
    ids = [case["id"] for case in inputs]
    if len(ids) != 82 or len(set(ids)) != len(ids) or set(ids) & {case["id"] for case in REPLAY.cases()}:
        raise RuntimeError("review boundary corpus has missing, repeated or overlapping IDs")
    outputs = [read_records(directory / name) for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in rows] != ids for rows in outputs):
        raise RuntimeError("review boundary observations are incomplete or reordered")
    first, second, candidate = outputs
    unstable = [case["id"] for case, a, b in zip(inputs, first, second, strict=True) if a != b]
    differences = [case["id"] for case, a, b in zip(inputs, first, candidate, strict=True) if a != b]
    if json.loads((directory / "diff.json").read_text()) != {"cases": len(inputs), "differences": differences, "unstable_originals": unstable, "ordering_waivers": []}:
        raise RuntimeError("review boundary summary differs from complete observations")
    provenance = json.loads((directory / "provenance.json").read_text())
    expected = {name: sources[name] for name in ("scripts/verify-release/main.go", "scripts/verify-release/native.go", "rust/verify-release-rs/reference/adapter.go.txt")}
    if (provenance.get("go", {}).get("sources") != expected
            or len(provenance.get("go", {}).get("binary_sha256", "")) != 64
            or provenance.get("generator_sha256") != sources["rust/verify-release-rs/reference/review_boundaries.py"]
            or provenance.get("inputs_sha256") != sources["rust/verify-release-rs/tests/review_boundaries.inputs.jsonl"]):
        raise RuntimeError("review boundary Go/generator provenance is stale")
    if unstable or differences:
        raise RuntimeError(f"review boundaries: {len(unstable)} unstable originals, {len(differences)} native differences")


def yaml_module():
    spec = importlib.util.spec_from_file_location("verifier_yaml_boundaries", CRATE / "reference/yaml_boundaries.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def require_yaml(directory, sources, *, review=False, numeric=False, candidate_sha256=None):
    """Bind raw YAML encodings and complete replies to the independent inputs."""
    module = yaml_module()
    if review and numeric:
        raise ValueError("select one independent YAML cohort")
    expected_inputs = module.numeric_cases() if numeric else module.review_cases() if review else module.cases()
    input_name = "rust/verify-release-rs/tests/" + ("yaml_numeric_review.inputs.jsonl" if numeric else "yaml_review_boundaries.inputs.jsonl" if review else "yaml_boundaries.inputs.jsonl")
    count = 28 if numeric else 25 if review else 94
    inputs = read_records(directory / "inputs.jsonl")
    if inputs != expected_inputs or (not (review or numeric) and inputs != module.generate_cases()):
        raise RuntimeError("YAML inputs differ from the frozen independent corpus")
    ids = [row["id"] for row in inputs]
    other_ids = {row["id"] for row in (
        REPLAY.cases() + REPLAY.review_module().cases(vars(REPLAY))
        + REPLAY.review_module().network_cases(vars(REPLAY))
        + REPLAY.gzip_module().cases() + REPLAY.gzip_module().window_cases()
        + ([] if numeric else module.numeric_cases())
        + ([] if review else module.review_cases())
        + ([] if not (review or numeric) else module.cases()))}
    if len(ids) != count or len(set(ids)) != count or set(ids) & other_ids:
        raise RuntimeError("YAML inputs have missing, repeated or overlapping IDs")
    outputs = [read_records(directory / name) for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in rows] != ids for rows in outputs):
        raise RuntimeError("YAML observations are incomplete or reordered")
    first, second, candidate = outputs
    unstable = [case["id"] for case, a, b in zip(inputs, first, second, strict=True) if a != b]
    differences = [case["id"] for case, a, b in zip(inputs, first, candidate, strict=True) if a != b]
    if json.loads((directory / "diff.json").read_text()) != {
            "cases": count, "differences": differences, "unstable_originals": unstable, "ordering_waivers": []}:
        raise RuntimeError("YAML summary differs from complete observations")
    provenance = json.loads((directory / "provenance.json").read_text())
    expected = {name: sources[name] for name in (
        "scripts/verify-release/main.go", "scripts/verify-release/native.go",
        "rust/verify-release-rs/reference/adapter.go.txt")}
    if (provenance.get("go", {}).get("sources") != expected
            or len(provenance.get("go", {}).get("binary_sha256", "")) != 64
            or provenance.get("generator_sha256") != sources["rust/verify-release-rs/reference/yaml_boundaries.py"]
            or provenance.get("inputs_sha256") != sources[input_name]
            or ((review or numeric) and (digest(directory / "inputs.jsonl") != sources[input_name]
                            or not candidate_sha256 or provenance.get("candidate_sha256") != candidate_sha256
                            or provenance.get("qualify_sha256") != sources["rust/verify-release-rs/reference/qualify.py"]))):
        raise RuntimeError("YAML Go/generator provenance is stale")
    if unstable or differences:
        raise RuntimeError(f"YAML boundaries: {len(unstable)} unstable originals, {len(differences)} native differences")


def require_network(directory, sources):
    """Require every exact wire input and reply; network errors have no waiver."""
    inputs = read_records(directory / "inputs.jsonl")
    expected_inputs = REPLAY.review_module().network_cases(vars(REPLAY))
    if inputs != expected_inputs:
        raise RuntimeError("network inputs differ from the current independent corpus")
    ids = [row["id"] for row in inputs]
    other_ids = {row["id"] for row in (
        REPLAY.cases() + REPLAY.review_module().cases(vars(REPLAY))
        + yaml_module().cases() + yaml_module().review_cases() + yaml_module().numeric_cases())}
    if len(ids) != 56 or len(set(ids)) != len(ids) or set(ids) & other_ids:
        raise RuntimeError("network inputs have missing, repeated or overlapping IDs")
    outputs = [read_records(directory / name) for name in (
        "original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in rows] != ids for rows in outputs):
        raise RuntimeError("network observations are incomplete or reordered")
    first, second, candidate = outputs
    unstable = [case["id"] for case, a, b in zip(inputs, first, second, strict=True) if a != b]
    differences = [case["id"] for case, a, b in zip(inputs, first, candidate, strict=True) if a != b]
    if json.loads((directory / "diff.json").read_text()) != {
            "cases": len(inputs), "differences": differences,
            "unstable_originals": unstable, "ordering_waivers": []}:
        raise RuntimeError("network summary differs from complete observations")
    provenance = json.loads((directory / "provenance.json").read_text())
    go_sources = {name: sources[name] for name in (
        "scripts/verify-release/main.go", "scripts/verify-release/native.go",
        "rust/verify-release-rs/reference/adapter.go.txt")}
    if (provenance.get("go", {}).get("sources") != go_sources
            or len(provenance.get("go", {}).get("binary_sha256", "")) != 64
            or provenance.get("generator_sha256") != sources["rust/verify-release-rs/reference/review_boundaries.py"]
            or provenance.get("qualify_sha256") != sources["rust/verify-release-rs/reference/qualify.py"]
            or provenance.get("inputs_sha256") != digest(directory / "inputs.jsonl")):
        raise RuntimeError("network Go/generator/input provenance is stale")
    if unstable or differences:
        raise RuntimeError(f"network boundaries: {len(unstable)} unstable originals, {len(differences)} native differences")


def require_gzip(directory, sources, candidate_sha256, *, window=False):
    """Gzip framing/offsets require complete ordered observations without waivers."""
    module = REPLAY.gzip_module()
    inputs = read_records(directory / "inputs.jsonl")
    if inputs != (module.window_cases() if window else module.cases()):
        raise RuntimeError("gzip inputs differ from the retained wire inputs")
    ids = [row["id"] for row in inputs]
    other_ids = {row["id"] for row in (
        REPLAY.cases() + REPLAY.review_module().cases(vars(REPLAY))
        + yaml_module().cases() + yaml_module().review_cases()
        + REPLAY.review_module().network_cases(vars(REPLAY))
        + (module.cases() if window else module.window_cases()))}
    if len(ids) != (1 if window else 38) or len(set(ids)) != len(ids) or set(ids) & other_ids:
        raise RuntimeError("gzip inputs have missing, repeated or overlapping IDs")
    outputs = [read_records(directory / name) for name in (
        "original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in rows] != ids for rows in outputs):
        raise RuntimeError("gzip observations are incomplete or reordered")
    first, second, candidate = outputs
    unstable = [case["id"] for case, a, b in zip(inputs, first, second, strict=True) if a != b]
    differences = [case["id"] for case, a, b in zip(inputs, first, candidate, strict=True) if a != b]
    if json.loads((directory / "diff.json").read_text()) != {
            "cases": len(inputs), "differences": differences,
            "unstable_originals": unstable, "ordering_waivers": []}:
        raise RuntimeError("gzip summary differs from complete observations")
    provenance = json.loads((directory / "provenance.json").read_text())
    go_sources = {name: sources[name] for name in (
        "scripts/verify-release/main.go", "scripts/verify-release/native.go",
        "rust/verify-release-rs/reference/adapter.go.txt")}
    if (provenance.get("go", {}).get("sources") != go_sources
            or len(provenance.get("go", {}).get("binary_sha256", "")) != 64
            or not candidate_sha256 or provenance.get("candidate_sha256") != candidate_sha256
            or provenance.get("generator_sha256") != sources["rust/verify-release-rs/reference/gzip_boundaries.py"]
            or provenance.get("qualify_sha256") != sources["rust/verify-release-rs/reference/qualify.py"]
            or provenance.get("inputs_sha256") != digest(directory / "inputs.jsonl")
            or provenance.get("source_sha256") != {name: sources[name] for name in module.SOURCES}):
        raise RuntimeError("gzip Go/candidate/source/input provenance is stale")
    if unstable or differences:
        raise RuntimeError(f"gzip boundaries: {len(unstable)} unstable originals, {len(differences)} native differences")


def focused_checks(run, cargo):
    """Reproduce failed decoder/transport tests before another complete replay."""
    for name, args in (
        ("focused-decoder-tests", ("--lib",)),
        ("focused-network-tests", ("--test", "network_contracts")),
    ):
        run.check(name, cargo("test", "--locked", "--offline", "--all-features", *args), 900)


def boundary_checks(run, cargo):
    """Compile new private and real-I/O tests before another full acceptance run."""
    for name, args in (
        ("boundary-unit-tests", ("--lib",)),
        ("boundary-io-tests", ("--test", "io_boundaries")),
    ):
        run.check(name, cargo("test", "--locked", "--offline", "--all-features", *args), 900)
    run.check("boundary-timezone-tests", ["cargo", "test", "--manifest-path",
              str(ROOT / "rust/go-timezone-rs/Cargo.toml"), "--locked", "--offline", "--lib"], 900)


def qualify(evidence, *, phase="full", target=None, run=None):
    if run is None:
        run = Run(evidence, target)
    elif run.state != evidence.resolve() or (target is not None and run.platform_target != target):
        raise ValueError("provided verifier runner has a different evidence directory or target")
    before, lock_hash, binaries = None, None, None
    try:
        before = source_identity()
        write_json(run.state / "sources.json", before)
        run.identity()
        identity = json.loads((run.state / "identity.json").read_text())
        identity.pop("coverage_limits", None)
        identity["scope"] = LIMITS
        identity["platform_target"] = run.platform_target
        write_json(run.state / "identity.json", identity)
        if f"release: {TOOLCHAIN}\n" not in identity["rust"]:
            raise RuntimeError("Rust toolchain differs from the qualification pin")
        expected_go = next(line.split()[1] for line in (ROOT / "go.mod").read_text().split("\n")
                           if line.startswith("toolchain "))
        if not run.command("go-version", ["go", "version"]).decode().startswith(f"go version {expected_go} "):
            raise RuntimeError("Go does not match the production toolchain directive")
        history_build = HISTORY.capture(run.command, run.env)
        write_json(run.state / "timezone-build.json", history_build)
        python = [sys.executable, "-B", "-W", "error::ResourceWarning"]
        run.check("controller-tests", [*python, "rust/reference/test_verifier_qualification.py"])
        run.check("reference-controller-tests", [*python, "-m", "unittest", "discover", "-s",
                  "rust/verify-release-rs/reference", "-p", "test_*.py"])
        online = dict(run.env, CARGO_NET_OFFLINE="false")
        if "GOPROXY" in os.environ:
            online["GOPROXY"] = os.environ["GOPROXY"]
        else:
            online.pop("GOPROXY", None)
        def cargo(verb, *args):
            return ["cargo", verb, "--manifest-path", str(MANIFEST), *args]
        lock_hash = resolve_lock(run, cargo, online)
        run.check("fetch-locked-rust", cargo("fetch", "--locked"), 600, online)
        run.check("fetch-go-reference", ["go", "mod", "download"], 600, online)
        run.attempt("resolved-decoder-backend", lambda: retain_decoder_backend(run, cargo))
        if phase in {"network", "contracts"}:
            target = "network_contracts" if phase == "network" else "contracts"
            run.check(f"focused-{phase}-tests", cargo("test", "--locked", "--offline", "--all-features",
                      "--test", target), 900)
            return run.failures
        run.check("format", cargo("fmt", "--all", "--", "--check"))
        run.check("strict-clippy", cargo("clippy", "--locked", "--offline", "--all-targets",
                  "--all-features", "--", "-D", "warnings"), 900)
        if phase == "focused":
            focused_checks(run, cargo)
            return run.failures
        if phase == "boundaries":
            boundary_checks(run, cargo)
            return run.failures
        built = run.check("candidate-binaries", cargo("build", "--locked", "--offline", "--all-features",
                          "--bins", "--message-format=json"), 1200)
        if built is not None:
            binaries = run.attempt("compiled-binary-attribution", lambda: compiled_binaries(built, run))
        run.check("native-tests", cargo("test", "--locked", "--offline", "--all-features", "--no-fail-fast"), 900)
        argv = [*python, "rust/verify-release-rs/reference/qualify.py", "--output", str(run.state / "replay")]
        if binaries is not None:
            argv += ["--candidate", str(binaries["verify-release-probe"])]
        else:
            run.failures.append({"name": "paired-replay", "error": "actual attributed native probe was not built"})
        run.check("fresh-go-native-replay", argv, 300)
        run.attempt("strict-replay-evidence", lambda: require_replay(run.state / "replay", before))
        run.attempt("strict-review-boundary-evidence", lambda: require_review(run.state / "replay/review-boundaries", before))
        run.attempt("strict-yaml-boundary-evidence", lambda: require_yaml(run.state / "replay/yaml-boundaries", before))
        run.attempt("strict-yaml-review-boundary-evidence", lambda: require_yaml(
            run.state / "replay/yaml-review-boundaries", before, review=True,
            candidate_sha256=digest(binaries["verify-release-probe"]) if binaries is not None else None))
        run.attempt("strict-yaml-numeric-boundary-evidence", lambda: require_yaml(
            run.state / "replay/yaml-numeric-boundaries", before, numeric=True,
            candidate_sha256=digest(binaries["verify-release-probe"]) if binaries is not None else None))
        run.attempt("strict-network-boundary-evidence", lambda: require_network(run.state / "replay/network-boundaries", before))
        run.attempt("strict-gzip-boundary-evidence", lambda: require_gzip(
            run.state / "replay/gzip-boundaries", before,
            digest(binaries["verify-release-probe"]) if binaries is not None else None))
        run.attempt("strict-gzip-window-evidence", lambda: require_gzip(
            run.state / "replay/gzip-window-boundaries", before,
            digest(binaries["verify-release-probe"]) if binaries is not None else None, window=True))
        run.attempt("replay-timezone-build-identity", lambda: require_timezone_replay(
            run.state / "replay", history_build))
        run.attempt("timezone-build-identity", lambda: HISTORY.validate_identity(
            json.loads((run.state / "timezone-build.json").read_text())))
    except BaseException as error:
        run.failures.append({"name": "qualification", "error": str(error)})
        if not isinstance(error, Exception):
            raise
    finally:
        if lock_hash is not None:
            run.attempt("lockfile-freshness", lambda: require_lock(lock_hash))
        if before is not None:
            run.attempt("source-freshness", lambda: require_sources(before))
        write_json(run.state / "result.json", {"complete": not run.failures, "failures": run.failures,
                   "commands": run.results, "lock_sha256": lock_hash, "scope": LIMITS,
                   "phase": phase, "full_replay": phase == "full",
                   "platform_target": run.platform_target, "core_case_count": CASE_COUNT})
    return run.failures


def require_sources(before):
    if source_identity() != before:
        raise RuntimeError("qualification changed original or candidate source bytes")


def require_lock(expected):
    if digest(CRATE / "Cargo.lock") != expected:
        raise RuntimeError("resolved graph changed after retention")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--phase", choices=("focused", "network", "contracts", "boundaries", "full"), default="full")
    parser.add_argument("--target", choices=TARGETS, default=None)
    options = parser.parse_args()
    def cancel(number, _frame):
        raise Cancelled(f"verifier qualification cancelled by signal {number}")
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        errors = qualify(options.evidence, phase=options.phase, target=options.target)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for error in errors:
        print(f"{error['name']}: {error['error']}")
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
