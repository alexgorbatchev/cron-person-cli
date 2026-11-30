"""Opt-in Linux x64 qualification of the standalone published-release verifier.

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
import shutil
import signal
import subprocess
import sys
import time
from types import SimpleNamespace


ROOT = Path(__file__).resolve().parents[2]
CRATE = ROOT / "rust/verify-release-rs"
MANIFEST = CRATE / "Cargo.toml"
HOST = "x86_64-unknown-linux-gnu"
TOOLCHAIN = "1.100.0"
CASE_COUNT = 256
BINARIES = frozenset(("verify-release", "verify-release-probe", "verify-release-version-fixture"))
SPEC = importlib.util.spec_from_file_location("verifier_qualification_native", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)
LIMITS = ("Standalone verifier Linux x64 compile/tests/paired observations only; "
          "decoder/order decisions, SDK gates, coverage, shadow/benchmark, six-host "
          "and actual twelve-archive acceptance remain separate requirements.")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


class Cancelled(BaseException):
    pass


class Run(NATIVE.Run):
    def __init__(self, evidence):
        evidence.resolve().mkdir(parents=True, exist_ok=False)
        super().__init__(SimpleNamespace(evidence=evidence, target=HOST, goos="linux",
                                         goarch="amd64", runner_arch="X64"))
        self.failures = []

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
                    try:
                        os.killpg(child.pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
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
        "rust/reference/test_verifier_qualification.py", ".github/workflows/rust-verifier-qualification.yml")]
    return {str(path.relative_to(ROOT)): digest(path) for path in sorted(paths)}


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
                or target.get("kind") != ["bin"] or path != run.output / name
                or name in found or not path.is_file()):
            raise RuntimeError(f"untrusted Cargo executable attribution for {name}")
        found[name] = path
    if set(found) != BINARIES:
        raise RuntimeError(f"Cargo did not prove all actual executables: {sorted(found)}")
    records = {}
    destination = run.state / "binaries"
    destination.mkdir()
    for name, path in sorted(found.items()):
        shutil.copy2(path, destination / name)
        records[name] = {"path": str(path), "sha256": digest(path),
                         "retained_sha256": digest(destination / name)}
        if records[name]["sha256"] != records[name]["retained_sha256"]:
            raise RuntimeError("retained executable changed during copy")
    write_json(run.state / "binaries.json", records)
    return found


def read_records(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8").split("\n") if line]


def require_replay(directory, sources):
    inputs = read_records(directory / "inputs.jsonl")
    ids = [row["id"] for row in inputs]
    if len(ids) != CASE_COUNT or len(set(ids)) != CASE_COUNT:
        raise RuntimeError("replay input count or identity is incomplete")
    outputs = [read_records(directory / name) for name in (
        "original-1.jsonl", "original-2.jsonl", "candidate.jsonl")]
    if any([row["id"] for row in output] != ids for output in outputs):
        raise RuntimeError("replay replies are missing, repeated or reordered")
    first, second, candidate = outputs
    unstable = [name for name, old, repeated in zip(ids, first, second, strict=True) if old != repeated]
    differences = [name for name, old, new in zip(ids, first, candidate, strict=True) if old != new]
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


def qualify(evidence):
    run = Run(evidence)
    before, lock_hash, binaries = None, None, None
    try:
        before = source_identity()
        write_json(run.state / "sources.json", before)
        run.identity()
        identity = json.loads((run.state / "identity.json").read_text())
        identity.pop("coverage_limits", None)
        identity["scope"] = LIMITS
        write_json(run.state / "identity.json", identity)
        if f"release: {TOOLCHAIN}\n" not in identity["rust"]:
            raise RuntimeError("Rust toolchain differs from the qualification pin")
        expected_go = next(line.split()[1] for line in (ROOT / "go.mod").read_text().split("\n")
                           if line.startswith("toolchain "))
        if not run.command("go-version", ["go", "version"]).decode().startswith(f"go version {expected_go} "):
            raise RuntimeError("Go does not match the production toolchain directive")
        python = [sys.executable, "-B", "-W", "error::ResourceWarning"]
        run.check("controller-tests", [*python, "rust/reference/test_verifier_qualification.py"])
        run.check("reference-controller-tests", [*python, "-m", "unittest", "discover", "-s",
                  "rust/verify-release-rs/reference", "-p", "test_qualify.py"])
        online = dict(run.env, CARGO_NET_OFFLINE="false")
        if "GOPROXY" in os.environ:
            online["GOPROXY"] = os.environ["GOPROXY"]
        else:
            online.pop("GOPROXY", None)
        def cargo(verb, *args):
            return ["cargo", verb, "--manifest-path", str(MANIFEST), *args]
        lock = CRATE / "Cargo.lock"
        existed = lock.exists()
        if not existed:
            run.check("initial-lockfile", cargo("generate-lockfile"), 600, online)
        if not lock.is_file():
            raise RuntimeError("no lockfile was generated; compilation cannot use an unfrozen graph")
        shutil.copyfile(lock, run.state / "Cargo.lock")
        lock_hash = digest(lock)
        write_json(run.state / "lockfile.json", {"sha256": lock_hash, "existing": existed,
                                                 "path": str(lock), "retained_sha256": digest(run.state / "Cargo.lock")})
        run.check("fetch-locked-rust", cargo("fetch", "--locked"), 600, online)
        run.check("fetch-go-reference", ["go", "mod", "download"], 600, online)
        run.check("format", cargo("fmt", "--all", "--", "--check"))
        run.check("strict-clippy", cargo("clippy", "--locked", "--offline", "--all-targets",
                  "--all-features", "--", "-D", "warnings"), 900)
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
                   "commands": run.results, "lock_sha256": lock_hash, "scope": LIMITS})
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
    options = parser.parse_args()
    def cancel(number, _frame):
        raise Cancelled(f"verifier qualification cancelled by signal {number}")
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        errors = qualify(options.evidence)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for error in errors:
        print(f"{error['name']}: {error['error']}")
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
