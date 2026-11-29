"""Measure the assembled Linux application without replacing failed acceptance checks.

Invoke with uv run --no-project python. Setup alone fetches dependencies. The app
workspace is instrumented; dependency libraries keep their separate coverage gates.
All LLVM mappings and raw child profiles are retained, including unsuccessful runs.
"""

import argparse
import gzip
import importlib.util
import json
from pathlib import Path
import shutil
import signal
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "application_coverage_dashboard", Path(__file__).with_name("dashboard-qualification.py"))
DASHBOARD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DASHBOARD)
LINUX = DASHBOARD.LINUX
NATIVE = DASHBOARD.NATIVE
NATIVE_APP = DASHBOARD.module("coverage_native_app", "application-native.py")
REPLAY = DASHBOARD.module("coverage_app_replay", "application-replay.py")
MANIFEST = ROOT / "rust/app/Cargo.toml"
LIMITS = {
    "scope": "assembled application production source on native Linux x64",
    "libraries": "dependency libraries retain their separate unchanged coverage and migration gates",
    "other_acceptance": "six-host application behavior, exact custom TZif, managed SDK provenance, real cron and UI evidence remain separate; no waiver is added",
}


def source_scope(root=ROOT):
    directory = root / "rust/app/src"
    if any(path.is_symlink() for path in directory.rglob("*")):
        raise ValueError("application source escapes its inventory through a symlink")
    sources = []
    for path in sorted(directory.rglob("*.rs")):
        resolved = path.resolve(strict=True)
        if path.is_symlink() or not resolved.is_relative_to(directory.resolve()):
            raise ValueError(f"application source escapes its inventory: {path}")
        sources.append(resolved)
    if not sources or len(set(sources)) != len(sources):
        raise ValueError("application production source inventory is empty or duplicated")
    return sources


def application_summary(report, details, sources, root=ROOT):
    # Reconstruct LLVM's own definition-group totals before excluding any inline
    # cfg(test) ranges. Dependencies, tests and macro mappings remain in the export.
    summary = LINUX.coverage_summary(report, details, sources, {}, root)
    summary["scope"] = "all compiled rust/app/src production source, including main, dispatch and fallback"
    summary["groups"] = {"first_party": summary["groups"]["first_party"]}
    selected = set(sources)
    summary["other_mapped_files"] = sorted({item["filename"] for data in report["data"]
        for item in data["files"] if Path(item["filename"]).resolve() not in selected})
    summary["compiler_filenames"] = {str(path.relative_to(root)): sorted({item["filename"]
        for data in report["data"] for item in data["files"]
        if Path(item["filename"]).resolve() == path}) for path in sources}
    summary["filename_resolution"] = (
        "Compiler filenames and source inventory use Path.resolve from the repository root; "
        "no basename, suffix, or foreign-checkout substitution is used. Missing mappings "
        "and duplicate canonical aliases fail LLVM reconstruction.")
    summary["attribution"] = (
        "The complete export retains test, dependency, generated and macro mappings. "
        "Only application src definition groups form this independent denominator; "
        "every inventoried application file must map and reconstruct exactly. "
        "Build scripts are build-tool source, outside the linked application scope.")
    return summary


def retain_profiles(state, scratch):
    profiles, records = LINUX.profile_manifest(scratch)
    manifest = json.dumps(records, indent=2) + "\n"
    (state / "coverage-profiles.json").write_text(manifest, encoding="utf-8")
    # Empty or corrupt files are evidence, not candidates for silent exclusion.
    with zipfile.ZipFile(state / "coverage-raw-profiles.zip", "w",
                         compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("coverage-profiles.json", manifest)
        for path in profiles:
            archive.write(path, path.name)
    return profiles


class Qualification(DASHBOARD.Qualification):
    def __init__(self, evidence, tool):
        if evidence.exists():
            raise ValueError("coverage evidence directory must be invocation-owned and new")
        super().__init__(evidence, tool)
        self.reference = NATIVE_APP.configure(self.run)
        for key in ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "LLVM_PROFILE_FILE"):
            self.run.env.pop(key, None)
        self.cli = REPLAY.ApplicationReplay(self.run, self.tool)

    @staticmethod
    def cargo(verb, *extra):
        arguments = ["cargo", verb, "--manifest-path", MANIFEST]
        if verb != "fmt":
            arguments += ["--locked", "--offline"]
        return [*arguments, *extra]

    def source_identity(self):
        return NATIVE_APP.source_snapshot(self.run)

    def host_identity(self):
        self.run.identity()
        identity = json.loads((self.run.state / "identity.json").read_text())
        identity.pop("coverage_limits", None)
        identity.update(scope=LIMITS["scope"], limits=LIMITS)
        self.write("identity.json", identity)

    def fresh_go(self):
        self.reference.parent.mkdir(exist_ok=True)
        reference = super().fresh_go(self.reference.parent)
        receipt = json.loads((self.run.state / "go-reference.json").read_text())
        receipt["limits"] = LIMITS
        self.write("go-reference.json", receipt)
        return reference

    def build_artifacts(self, name, verb, *extra):
        output = self.check(name, lambda: self.command(name,
            self.cargo(verb, *extra, "--message-format=json"), timeout=1200))
        # A failing Cargo command can still have produced valid current objects.
        paths = LINUX.artifacts(output if output is not None else self.stdout(name), MANIFEST)
        self.write(name + "-artifacts.json", {key: str(path) for key, path in paths.items()})
        return paths

    def cli_replay(self, name, executable, native=False):
        if executable is None:
            raise ValueError("CLI replay prerequisite executable did not build")
        return self.cli.replay(name, executable, native)

    def native_http_replay(self, candidate):
        fallback = self.run.state / "native-http-fallback.log"
        fallback.unlink(missing_ok=True)
        environment = dict(self.run.env,
            CRON_PERSON_GO_REFERENCE=str(self.run.state / "absent-http-go-reference"),
            RUST_ANYTHING_FALLBACK_LOG=str(fallback))
        self.replay("native-http-replay", candidate, environment)
        if not fallback.exists() or fallback.read_bytes():
            raise ValueError("native HTTP replay did not measure zero Go fallbacks")

    def process_consumer(self, reference, candidate):
        if reference is None or candidate is None:
            raise ValueError("real exec consumer requires both freshly built binaries")
        with tempfile.TemporaryDirectory(prefix="application-coverage-exec-", dir=ROOT / ".tmp") as directory:
            root = Path(directory)
            project = root / "project"
            project.mkdir()
            (root / ".cronrc").write_text("# ancestor boundary\n")
            (project / ".cronrc").write_text("VALUE=from-file\n@daily true\n")
            store = root / "state/allowed.json"
            config = root / "config.json"
            fallback = root / "fallback.log"
            environment = dict(self.run.env, HOME=str(root), USERPROFILE=str(root),
                SHELL="/bin/sh", TZ="UTC", AGENT="1", RUST_ANYTHING_FALLBACK_LOG=str(fallback),
                CRON_PERSON_GO_REFERENCE=str(root / "absent-go-reference"))
            results = []
            for name, binary in (("go", reference), ("rust", candidate)):
                if store.parent.exists():
                    shutil.rmtree(store.parent)
                fallback.unlink(missing_ok=True)
                prefix = [binary, "--store", store, "--config", config]
                self.command("consumer-" + name + "-allow", [*prefix, "allow", project], env=environment)
                script = "printf '%s\\n' \"$VALUE\"; cat; printf complete >&2"
                argv = [*prefix, "exec", project, "--", script]
                with self.run.child(argv, cwd=root, env=environment) as child:
                    out, err = child.communicate(b"stdin-data\n", timeout=15)
                    status = child.returncode
                (self.run.state / ("consumer-" + name + ".stdout")).write_bytes(out)
                (self.run.state / ("consumer-" + name + ".stderr")).write_bytes(err)
                metadata = list((store.parent / "runs").glob("*/*/meta.json"))
                if len(metadata) != 1:
                    raise ValueError(f"{name}: real exec did not persist exactly one history record")
                record = json.loads(metadata[0].read_text())
                if not all(record.get(key) for key in ("id", "started_at", "finished_at")):
                    raise ValueError(f"{name}: completed exec lacks run identity/timestamps")
                stable = {key: record.get(key) for key in (
                    "task_id", "dir", "command", "trigger", "status", "exit_code",
                    "error", "warnings", "truncated")}
                if name == "rust" and (not fallback.exists() or fallback.read_bytes()):
                    raise ValueError("real exec consumer did not measure zero Go fallbacks")
                self.write("consumer-" + name + "-history.json", record)
                results.append((status, out, err, stable))
            if results[0] != results[1] or results[0][0] != 0:
                raise ValueError("real exec/stdin/environment/history contract differs from genuine Go")
            self.write("process-consumer.json", {"equal": True, "native_fallbacks": 0,
                "status": results[1][0], "history": results[1][3]})

    def consumers(self, reference):
        paths = self.build_artifacts("instrumented-app-build", "build")
        tests = self.build_artifacts("instrumented-test-build", "test", "--no-run")
        paths.update({"test-" + name: path for name, path in tests.items()})
        self.check("full-unfiltered-app-tests", lambda: self.command("full-unfiltered-app-tests",
            self.cargo("test", "--no-fail-fast"), timeout=1800))
        for name in ("help", "help_parser", "completion"):
            self.check("fresh-go-" + name, lambda name=name: self.command("fresh-go-" + name,
                self.cargo("test", "--test", name, "--", "--ignored"), timeout=900))
        self.check("fresh-go-cli-replay", lambda: self.cli_replay("fresh-go-cli-replay", reference))
        candidate = paths.get("cron-person")
        self.check("native-cli-replay", lambda: self.cli_replay("native-cli-replay", candidate, native=True))
        self.check("fresh-go-http-replay", lambda: self.replay("fresh-go-http-replay", reference))
        self.check("native-http-replay", lambda: self.native_http_replay(candidate))
        with LINUX.coverage_exit_barrier(self.run):
            self.check("real-exec-history-consumer", lambda: self.process_consumer(reference, candidate))
        return paths

    def export(self, scratch, paths, sources):
        profiles = retain_profiles(self.run.state, scratch)
        if not profiles or not paths:
            raise ValueError("coverage requires actual Cargo objects and fresh process profiles")
        binaries = sorted(set(paths.values()))
        if any(not path.is_file() for path in binaries):
            raise ValueError("an actual Cargo executable artifact is absent")
        sysroot = Path(self.command("coverage-sysroot", ["rustc", "--print", "sysroot"]).decode().strip())
        llvm = sysroot / "lib/rustlib/x86_64-unknown-linux-gnu/bin"
        merged = scratch / "merged.profdata"
        self.command("coverage-merge", [llvm / "llvm-profdata", "merge", "-sparse",
                                       *profiles, "-o", merged])
        arguments = [llvm / "llvm-cov", "export", "-instr-profile=" + str(merged), binaries[0]]
        for binary in binaries[1:]:
            arguments += ["-object", binary]
        # No filename filter: retain all mappings, including macro/generated origins.
        raw = self.command("coverage-export", arguments)
        (self.run.state / "coverage.json.gz").write_bytes(gzip.compress(raw, mtime=0))
        (self.run.state / "coverage-export.log").unlink()
        arguments[1] = "report"
        details = self.command("coverage-functions", [*arguments, "--show-functions",
            "--show-branch-summary=false", "--show-mcdc-summary=false", "--use-color=false", *sources])
        summary = application_summary(json.loads(raw), LINUX.function_report(details.decode()), sources)
        summary.update(objects=list(map(str, binaries)), profile_files=len(profiles), limits=LIMITS)
        summary["llvm"] = self.command("coverage-llvm-version", [llvm / "llvm-cov", "--version"]).decode().strip()
        self.write("coverage-summary.json", summary)
        LINUX.enforce(summary)

    def coverage(self, reference):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        sources = source_scope()
        self.write("coverage-source-scope.json", {"threshold": 90,
            "sources": {str(path.relative_to(ROOT)): DASHBOARD.digest(path) for path in sources},
            "build_tool_source": ["rust/app/build.rs", "rust/app/build_version.rs"],
            "omitted_application_files": []})
        with LINUX.coverage_profile_directory(self.run.state, ROOT / ".tmp") as scratch:
            before = self.run.env
            self.run.env = dict(before, CARGO_INCREMENTAL="0",
                RUSTC_WORKSPACE_WRAPPER=str(ROOT / "rust/reference/linux-coverage-rustc.py"),
                LLVM_PROFILE_FILE=str(scratch / "%p.profraw"))
            paths = {}
            try:
                value = self.check("application-consumers", lambda: self.consumers(reference))
                if value is not None:
                    paths = value
                else:
                    # A consumer exception must not discard already-built Cargo objects.
                    for name, prefix in (("instrumented-app-build", ""), ("instrumented-test-build", "test-")):
                        paths.update({prefix + key: path for key, path in
                                      LINUX.artifacts(self.stdout(name), MANIFEST).items()})
                self.check("application-coverage-export", lambda: self.export(scratch, paths, sources))
            finally:
                try:
                    retain_profiles(self.run.state, scratch)
                finally:
                    self.run.env = before

    def qualify(self):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        result = {"complete": False, "limits": LIMITS}
        try:
            # A wrong host prevents dependent execution, rather than producing foreign proof.
            self.host_identity()
            result["revision"] = self.command("revision", ["git", "rev-parse", "HEAD"]).decode().strip()
            before = self.source_identity()
            corpus = {"cli": REPLAY.identity(REPLAY.BASELINE), "http": DASHBOARD.baseline_identity()}
            self.write("source-before.json", before)
            self.write("corpus-before.json", corpus)
            self.check("http-replay-tool-identity", self.tool_identity)
            self.check("cli-replay-tool-identity", self.cli.tool_identity)
            reference = self.check("fresh-go-reference", self.fresh_go)
            self.check("app-format", lambda: self.command("app-format",
                self.cargo("fmt", "--all", "--", "--check")))
            self.check("app-coverage", lambda: self.coverage(reference))
            after = self.source_identity()
            if before != after or corpus != {
                    "cli": REPLAY.identity(REPLAY.BASELINE), "http": DASHBOARD.baseline_identity()}:
                raise ValueError("source or original replay inputs changed during coverage qualification")
            self.check("source-clean", lambda: self.command("source-clean", ["git", "diff", "--exit-code"]))
            result["complete"] = not self.failures
        except BaseException as error:
            self.failures.append({"name": "qualification", "type": type(error).__name__, "error": str(error)})
            if not isinstance(error, Exception):
                raise
        finally:
            result.update(failures=self.failures, phases=self.phases, commands=self.run.results)
            self.write("application-coverage-result.json", result)
        return self.failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    arguments = parser.parse_args()

    def cancel(number, _frame):
        raise NATIVE_APP.RELEASE.RELEASE.CommandCancelled(number)

    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        failures = Qualification(arguments.evidence, arguments.tool).qualify()
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for failure in failures:
        print(f"{failure['name']}: {failure['error']}")
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
