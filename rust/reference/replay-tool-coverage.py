"""Measure the managed reference module with complete LLVM attribution.

Run only on the hosted qualification runner. The full export is retained; the
new module and its complete submodule are the declared independent denominator.
Existing tool source remains visible without claiming whole-tool coverage.
"""

import argparse
import importlib.util
import json
from pathlib import Path
import signal

ROOT = Path(__file__).resolve().parents[2]


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


ACCOUNTING = module("replay_tool_llvm_accounting", "application-coverage.py")
VERIFIER = module("replay_tool_command_owner", "verifier-qualification.py")
LINUX = ACCOUNTING.LINUX
SOURCES = ("src/managed_go_reference.rs", "src/managed_go_reference/extended.rs",
           "src/source_attribution.rs")
LIMITS = {
    "scope": "complete managed Go reference module, every production submodule and ordinary source attribution",
    "threshold": {"lines": 90, "functions": 90},
    "other_source": "The full compiler export retains every other tool mapping; this is not a whole-tool coverage claim.",
    "acceptance": "Independent source review, genuine SDK parity, composed lift tests and application acceptance remain separate.",
}


def source_inventory(source):
    source = source.resolve(strict=True)
    files = [source / name for name in SOURCES]
    if (source / "src/managed_go_reference").is_symlink():
        raise ValueError("managed reference source escapes its inventory")
    actual = {path.relative_to(source).as_posix()
              for path in (source / "src/managed_go_reference").rglob("*.rs")}
    if actual != {name for name in SOURCES if name.startswith("src/managed_go_reference/")}:
        raise ValueError("managed reference submodule inventory changed; include every production source")
    for path in files:
        if path.is_symlink() or not path.resolve(strict=True).is_relative_to(source):
            raise ValueError("managed reference source escapes its inventory")
    return files


def executable_objects(output, manifest):
    objects = {}
    for row in output.split(b"\n"):
        if not row.startswith(b"{"):
            continue
        for name, path in LINUX.artifacts(row, manifest).items():
            if not path.is_file():
                raise ValueError("actual instrumented Cargo executable is absent")
            objects[f"{name}/{path}"] = path
    return objects


def instrumented_environment(environment, source, scratch):
    result = dict(environment)
    result.pop("RUSTC_WRAPPER", None)
    # Cargo hashes the workspace wrapper into artifact identities. A general
    # RUSTC_WRAPPER can otherwise reuse an uninstrumented, already-fresh crate.
    result.update(REPLAY_TOOL_COVERAGE_SOURCE=str(source),
        RUSTC_WORKSPACE_WRAPPER=str(ROOT / "rust/reference/replay-tool-coverage-rustc.py"),
        CARGO_INCREMENTAL="0", LLVM_PROFILE_FILE=str(scratch / "%p-%m.profraw"))
    return result


class Exporter(ACCOUNTING.CoverageExporter):
    coverage_scope = LIMITS["scope"]
    coverage_attribution = "Every selected source must reconstruct against the unfiltered LLVM export. Test and foreign macro origins remain retained outside the production denominator."
    coverage_limits = LIMITS
    coverage_stdout_suffix = ".stdout.log"
    coverage_timeout_suffix = ".stdout.log"

    def __init__(self, run):
        self.run = run

    def command(self, name, argv, timeout=900, env=None):
        return self.run.command(name, argv, timeout, env)

    def check(self, name, operation):
        return self.run.attempt(name, operation)

    def write(self, name, value):
        VERIFIER.write_json(self.run.state / name, value)


def qualify(source, evidence):
    source = source.resolve(strict=True)
    run = VERIFIER.Run(evidence, "linux/amd64")
    result = {"complete": False, "limits": LIMITS}
    objects = {}
    try:
        sources = source_inventory(source)
        before = {str(path.relative_to(ROOT)): VERIFIER.digest(path) for path in sources}
        VERIFIER.write_json(run.state / "coverage-source-scope.json", before)
        if VERIFIER.native_target() != "linux/amd64":
            raise ValueError("replay tool coverage requires native Linux x64")
        result["revision"] = run.command("revision", ["git", "rev-parse", "HEAD"]).decode().strip()
        with LINUX.coverage_profile_directory(run.state, ROOT / ".tmp") as scratch:
            run.env = instrumented_environment(run.env, source, scratch)
            try:
                run.attempt("instrumented-tool-tests", lambda: run.command("instrumented-tool-tests",
                    ["cargo", "test", "--manifest-path", source / "Cargo.toml", "--locked", "--offline",
                     "--lib", "--message-format=json", "--no-fail-fast"], timeout=1200))
                output = run.state / "instrumented-tool-tests.stdout.log"
                if output.is_file():
                    objects.update(executable_objects(output.read_bytes(), source / "Cargo.toml"))
                run.attempt("managed-module-coverage", lambda: Exporter(run).export(scratch, objects, sources))
            finally:
                ACCOUNTING.retain_profiles(run.state, scratch)
        if before != {str(path.relative_to(ROOT)): VERIFIER.digest(path) for path in sources}:
            raise ValueError("coverage changed its selected production source")
        result["complete"] = not run.failures
    except BaseException as error:
        run.failures.append({"name": "coverage-qualification", "error": str(error)})
    finally:
        result["failures"] = run.failures
        VERIFIER.write_json(run.state / "coverage-result.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    args = parser.parse_args()
    def cancelled(number, _frame):
        raise VERIFIER.Cancelled(f"replay tool coverage cancelled by signal {number}")
    signal.signal(signal.SIGTERM, cancelled)
    signal.signal(signal.SIGINT, cancelled)
    result = qualify(args.source, args.evidence)
    print(json.dumps(result, indent=2))
    raise SystemExit(not result["complete"])


if __name__ == "__main__":
    main()
