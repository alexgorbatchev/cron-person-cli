"""Measure native verifier sources using its complete genuine paired replay.

Preserve failed acceptance and every process profile. This independent Linux
coverage check does not replace SDK gates, six-host or published-archive checks.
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


VERIFIER = module("coverage_verifier", "verifier-qualification.py")
ACCOUNTING = module("verifier_llvm_accounting", "application-coverage.py")
LINUX = ACCOUNTING.LINUX
MANIFEST = VERIFIER.MANIFEST
TIMEZONE = ROOT / "rust/go-timezone-rs/Cargo.toml"
LIMITS = {
    "scope": "standalone verifier and shared timezone source on native Linux x64",
    "inventory": "all verifier src, including executable entry, library and characterization transport; all shared timezone production source compiled on this host",
    "other_acceptance": "SDK gates, six-host behavior, actual twelve archives, shadow and benchmarks remain separate; no known difference is added",
}
SOURCES = ("rust/verify-release-rs/src", "rust/go-timezone-rs/src")
CFG_SOURCES = {
    **ACCOUNTING.LINUX_CFG_SOURCES,
    "rust/verify-release-rs/src/config_yaml.rs": "ed13c000ae32f7f807e673ef00ec5b9a41c664c361f5cee21c78892c8cd29291",
}
EXCLUSIONS = {
    **ACCOUNTING.LINUX_PLATFORM_EXCLUSIONS,
    **{f"rust/verify-release-rs/src/config_yaml/{name}.rs": {
        "reason": "This complete regression module is reachable only through its explicitly #[cfg(test)] declaration.",
        "cfg_sources": ("rust/verify-release-rs/src/config_yaml.rs",),
    } for name in ("merge_regressions", "review_regressions")},
}


def source_inventory(root=ROOT):
    return ACCOUNTING.source_inventory(root, directories=SOURCES,
        exclusions=EXCLUSIONS, cfg_sources=CFG_SOURCES)


def source_identity():
    paths = [Path(__file__), Path(__file__).with_name("verifier-coverage-rustc.py"),
             Path(__file__).with_name("test_verifier_coverage.py"),
             Path(__file__).with_name("application-coverage.py"),
             Path(__file__).with_name("test_application_coverage.py"),
             Path(__file__).with_name("dashboard-qualification.py"),
             Path(__file__).with_name("linux-qualification.py"),
             ROOT / ".github/workflows/rust-verifier-coverage.yml",
             ROOT / ".github/workflows/rust-migration.yml", TIMEZONE,
             TIMEZONE.with_name("Cargo.lock")]
    return {**VERIFIER.source_identity(), **{
        path.relative_to(ROOT).as_posix(): VERIFIER.digest(path) for path in paths}}


def executable_objects(output):
    result = {}
    # One Cargo target can emit both its ordinary executable and a test
    # executable. Keep both actual paths rather than overwriting by target name.
    for line in output.split(b"\n"):
        if not line.startswith(b"{"):
            continue
        for manifest in (MANIFEST, TIMEZONE):
            for name, path in LINUX.artifacts(line, manifest).items():
                if not path.is_file():
                    raise ValueError(f"attributed Cargo object is absent: {path}")
                result[f"{manifest.parent.name}/{name}/{path}"] = path
    return result


class CoverageRun(VERIFIER.Run):
    def __init__(self, evidence):
        super().__init__(evidence, "linux/amd64")
        if VERIFIER.native_target() != "linux/amd64":
            raise ValueError("verifier coverage requires native Linux x64")
        self.objects = {}

    def command(self, name, argv, timeout=300, env=None):
        # Retain test executables from Cargo's actual JSON, including partial
        # objects emitted before a failing build or test. No guessed paths.
        if name == "native-tests":
            argv = [*argv, "--message-format=json"]
        try:
            return super().command(name, argv, timeout, env)
        finally:
            if name in ("candidate-binaries", "native-tests", "shared-timezone-tests"):
                output = self.state / (name + ".stdout.log")
                if output.is_file():
                    self.attempt(name + "-object-attribution", lambda:
                        self.objects.update(executable_objects(output.read_bytes())))


class Exporter(ACCOUNTING.CoverageExporter):
    coverage_scope = LIMITS["scope"]
    coverage_attribution = LIMITS["inventory"] + "; every selected file must reconstruct against the full LLVM export. Only audited platform/test modules and inline test definitions are omitted."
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

    def coverage_summary(self, report, details, sources):
        summary = super().coverage_summary(report, details, sources)
        for package in ("verify-release-rs", "go-timezone-rs"):
            selected = [value for path, value in summary["files"].items()
                        if path.startswith(f"rust/{package}/src/")]
            if not selected:
                raise ValueError(f"coverage package has no production mappings: {package}")
            summary["groups"][package] = {}
            for metric in ("lines", "functions"):
                count = sum(item[metric]["count"] for item in selected)
                covered = sum(item[metric]["covered"] for item in selected)
                if not count:
                    raise ValueError(f"coverage package has an empty {metric} denominator: {package}")
                summary["groups"][package][metric] = {
                    "count": count, "covered": covered, "percent": covered * 100 / count}
        return summary


def qualify(evidence):
    run = CoverageRun(evidence)
    before = None
    result = {"complete": False, "limits": LIMITS}
    try:
        before = source_identity()
        VERIFIER.write_json(run.state / "coverage-source-before.json", before)
        sources, excluded = source_inventory()
        VERIFIER.write_json(run.state / "coverage-source-scope.json", {
            "platform": "linux/amd64", "threshold": 90,
            "sources": {path.relative_to(ROOT).as_posix(): VERIFIER.digest(path) for path in sources},
            "audited_exclusions": excluded, "limits": LIMITS})
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with LINUX.coverage_profile_directory(run.state, ROOT / ".tmp") as scratch:
            original = run.env
            run.env = {key: value for key, value in original.items()
                       if key not in ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "LLVM_PROFILE_FILE")}
            run.env.update(CARGO_INCREMENTAL="0",
                RUSTC_WRAPPER=str(ROOT / "rust/reference/verifier-coverage-rustc.py"),
                LLVM_PROFILE_FILE=str(scratch / "%p.profraw"))
            try:
                # Exactly the ordinary full native/replay controller: two fresh
                # Go originals, all cohorts and every strict proof are retained.
                VERIFIER.qualify(evidence, phase="full", target="linux/amd64", run=run)
                # The timezone package has its own lockfile. The verifier resolves
                # its graph anew, so its fetch need not cover these versions.
                run.check("fetch-locked-timezone", ["cargo", "fetch", "--manifest-path", TIMEZONE, "--locked"],
                    600, dict(run.env, CARGO_NET_OFFLINE="false"))
                run.check("shared-timezone-tests", ["cargo", "test", "--manifest-path", TIMEZONE,
                    "--locked", "--offline", "--all-features", "--no-fail-fast", "--message-format=json"], 900)
                run.attempt("verifier-coverage-export", lambda:
                    Exporter(run).export(scratch, run.objects, sources))
            finally:
                try:
                    ACCOUNTING.retain_profiles(run.state, scratch)
                finally:
                    run.env = original
        if before != source_identity():
            raise ValueError("verifier coverage changed its source or original inputs")
        result["complete"] = not run.failures
    except BaseException as error:
        run.failures.append({"name": "coverage-qualification", "error": str(error)})
        if not isinstance(error, Exception):
            raise
    finally:
        result.update(failures=run.failures, commands=run.results)
        VERIFIER.write_json(run.state / "coverage-result.json", result)
    return run.failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", required=True, type=Path)
    arguments = parser.parse_args()

    def cancel(number, _frame):
        raise VERIFIER.Cancelled(f"verifier coverage cancelled by signal {number}")

    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        failures = qualify(arguments.evidence)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for failure in failures:
        print(f"{failure['name']}: {failure['error']}")
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
