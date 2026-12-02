"""Hosted Linux qualification of the native dashboard, without migration activation.

Use uv run --no-project python. Setup fetches dependencies; every qualification
command runs offline. The ordinary fresh Go build is attributed here, but its
native SDK closure and the managed-reference migration gate remain unqualified.
"""
import argparse
import gzip
import hashlib
from html.parser import HTMLParser
import importlib.util
import json
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from types import SimpleNamespace


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "rust/dashboard-rs/Cargo.toml"
BASELINE = ROOT / "rust/http-baseline/rust/app-cases"
TOOL_REVISION = "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b"
PATCH_SHA256 = "369f02623187f49d6fc5e5cb15415f79b43a1379e8d10c844111d012af1a60eb"
REQUESTS = 337
LIMITS = {
    "managed_reference_gate": "blocked: native SDK/CGO provenance requires its separate architecture decision and qualification",
    "extended_bridge_recording": "pending: the separate 140-case original recording and genuine bridge gate are not replaced by HTTP replay",
    "application_acceptance": "not established: dashboard application wiring, UI review and other native hosts require parent qualification",
}


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "rust/reference" / filename)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


NATIVE = module("dashboard_native_ci", "native-ci.py")
LINUX = module("dashboard_linux_qualification", "linux-qualification.py")


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def json_stream(data):
    """Decode go list's concatenated objects, which are not JSONL."""
    text = data.decode()
    decoder = json.JSONDecoder()
    offset = 0
    while offset < len(text):
        while offset < len(text) and text[offset].isspace():
            offset += 1
        if offset < len(text):
            value, offset = decoder.raw_decode(text, offset)
            yield value


def baseline_identity():
    config = json.loads((BASELINE / "rust-anything.json").read_text())
    names = config["recorded"]
    actual = {path.stem for path in (BASELINE / "http").glob("*.toml")}
    if len(names) != REQUESTS or len(set(names)) != REQUESTS or set(names) != actual:
        raise ValueError("HTTP corpus must retain exactly the original 337 named requests")
    return {str(path.relative_to(BASELINE)): digest(path)
            for path in sorted(BASELINE.rglob("*")) if path.is_file()}


class BundleLinks(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.links = {"style": [], "script": []}
        self.feed(text)
        for kind, links in self.links.items():
            suffix = ".css" if kind == "style" else ".js"
            if len(links) != 1 or not links[0].startswith("./"):
                raise ValueError("dashboard index must name exactly one local " + kind)
            name = links[0][2:]
            if Path(name).name != name or "\\" in name or not name.endswith(suffix):
                raise ValueError("dashboard bundle asset must be a plain filename")

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "link" and "stylesheet" in attrs.get("rel", "").split():
            self.links["style"].append(attrs.get("href", ""))
        if tag == "script" and "src" in attrs:
            self.links["script"].append(attrs["src"])


def prepare_static_assets(copied):
    """Project current committed representations into a disposable replay copy.

    Keep original request identities and every protocol assertion. The UI bundle
    is the independent expected-byte source for both fresh Go and native Rust.
    """
    if copied.resolve() == BASELINE.resolve():
        raise ValueError("static asset preparation requires a disposable corpus copy")
    assets = ROOT / "cmd/cron-person/dashboard-assets"
    index = assets / "index.html"
    if index.is_symlink() or not index.is_file():
        raise ValueError("dashboard index must be a regular committed asset")
    current = BundleLinks(index.read_text())
    original = BundleLinks((copied / "http/step-000-static-index.body").read_text())
    cases = [("step-000-static-index", "/", "index.html"),
        ("step-001-static-style", "/" + original.links["style"][0][2:], current.links["style"][0][2:]),
        ("step-002-static-script", "/" + original.links["script"][0][2:], current.links["script"][0][2:]),
        ("step-003-static-notices", "/THIRD_PARTY_NOTICES.txt", "THIRD_PARTY_NOTICES.txt")]
    prepared = []
    for name, old_path, asset_name in cases:
        source = assets / asset_name
        if source.is_symlink() or not source.is_file():
            raise ValueError("dashboard representation must be a regular committed asset: " + asset_name)
        request = copied / "http" / (name + ".toml")
        body = request.with_suffix(".body")
        text = request.read_text()
        data = tomllib.loads(text)
        if data["request"]["method"] != "GET" or data["request"]["path"] != old_path:
            raise ValueError("unexpected static replay request: " + name)
        new_path = "/" if asset_name == "index.html" else "/" + asset_name
        before = {"request": digest(request), "body": digest(body)}
        if old_path != new_path:
            field = "path = " + json.dumps(old_path)
            if text.count(field) != 1:
                raise ValueError("ambiguous static replay request path: " + name)
            request.write_text(text.replace(field, "path = " + json.dumps(new_path), 1))
        body.write_bytes(source.read_bytes())
        prepared.append({"case": name, "path": new_path, "asset": asset_name,
            "before": before, "after": {"request": digest(request), "body": digest(body)},
            "asset_sha256": digest(source)})
    return prepared


class Qualification:
    def __init__(self, evidence, tool):
        self.run = NATIVE.Run(SimpleNamespace(evidence=evidence, target="x86_64-unknown-linux-gnu",
                                             goos="linux", goarch="amd64", runner_arch="X64"))
        self.tool = tool.resolve()
        self.tool_valid = False
        self.failures = []
        self.phases = []

    def write(self, name, value):
        (self.run.state / name).write_text(json.dumps(value, indent=2) + "\n")

    def check(self, name, action):
        started = time.monotonic()
        phase = {"name": name}
        try:
            value = action()
            phase["status"] = "passed"
            return value
        except Exception as error:
            phase.update(status="failed", type=type(error).__name__, error=str(error))
            self.failures.append(dict(phase))
            if isinstance(error, subprocess.TimeoutExpired):
                # Run owns group termination/reaping; retain partial streams too.
                (self.run.state / (name + "-timeout.log")).write_bytes(
                    (error.output or b"") + b"\n--- stderr ---\n" + (error.stderr or b""))
        finally:
            phase["seconds"] = round(time.monotonic() - started, 3)
            self.phases.append(phase)
            self.write(name + "-phase.json", phase)

    def command(self, name, argv, timeout=900, env=None):
        return self.run.command(name, argv, timeout=timeout, env=env)

    def stdout(self, name):
        path = self.run.state / (name + ".log")
        return path.read_bytes().split(b"\n--- stderr ---\n", 1)[0] if path.exists() else b""

    @staticmethod
    def cargo(verb, mode="default", *extra):
        args = ["cargo", verb, "--manifest-path", MANIFEST]
        if verb != "fmt":
            args += ["--locked", "--offline"]
        if mode == "plain":
            args.append("--no-default-features")
        return [*args, *extra]

    def source_identity(self):
        tracked = self.command("tracked-source-paths", ["git", "ls-files", "-z"])
        selected = [path.decode() for path in tracked.split(b"\0") if path and (
            path.startswith((b"cmd/", b"internal/", b"rust/")) or path in (
                b"go.mod", b"go.sum", b".github/workflows/rust-dashboard-qualification.yml"))]
        # Git supplies the published input inventory; never descend into ignored targets.
        return {name: digest(ROOT / name) for name in sorted(selected)}

    def tool_identity(self):
        directory = self.tool.parent
        if (directory / "upstream-revision.txt").read_text().strip() != TOOL_REVISION:
            raise ValueError("unexpected replay tool upstream revision")
        if digest(directory / "applied.patch") != PATCH_SHA256:
            raise ValueError("unexpected replay tool source-attribution patch")
        expected = (directory / "SHA256SUMS").read_text().split()
        if expected != [digest(self.tool), "rust-anything"]:
            raise ValueError("replay tool artifact checksum differs")
        version = self.command("replay-tool-version", [self.tool, "--version"]).decode().strip()
        bun = self.command("bun-version", ["bun", "--version"]).decode().strip()
        self.write("replay-tool.json", {"sha256": digest(self.tool), "version": version,
                   "upstream_revision": TOOL_REVISION, "patch_sha256": PATCH_SHA256, "bun": bun})
        self.tool_valid = True

    def host_identity(self):
        self.run.identity()
        path = self.run.state / "identity.json"
        identity = json.loads(path.read_text())
        identity.pop("coverage_limits", None)
        identity.update(scope="native dashboard library and real HTTP listener on Linux x64", limits=LIMITS)
        self.write("identity.json", identity)

    def fresh_go(self, scratch):
        environment = json.loads(self.command("go-build-environment", ["go", "env", "-json",
            "GOOS", "GOARCH", "GOVERSION", "GOROOT", "GOTOOLDIR", "GOEXPERIMENT", "GOFLAGS",
            "CGO_ENABLED", "CC", "CXX", "CGO_CFLAGS", "CGO_CPPFLAGS", "CGO_CXXFLAGS", "CGO_LDFLAGS"]))
        packages = list(json_stream(self.command("go-selected-packages", ["go", "list", "-deps", "-json",
                                                                         "./cmd/cron-person"])))
        inputs = set()
        for package in packages:
            for field in ("GoFiles", "CgoFiles", "CFiles", "CXXFiles", "MFiles", "HFiles",
                          "FFiles", "SFiles", "SwigFiles", "SwigCXXFiles", "SysoFiles", "EmbedFiles"):
                inputs.update((Path(package["Dir"]) / name).resolve() for name in package.get(field, []))
        before = {str(path): digest(path) for path in sorted(inputs)}
        self.write("go-selected-source.json", {"environment": environment, "sources": before,
                   "native_sdk_closure": "unqualified; selected package files do not close transitive native SDK inputs"})
        binary = scratch / "cron-person-go-reference"
        # Force a fresh ordinary build, retaining the selected cgo behavior.
        self.command("build-current-go-reference", ["go", "build", "-a", "-o", binary, "./cmd/cron-person"])
        if before != {str(path): digest(path) for path in sorted(inputs)}:
            raise ValueError("selected Go source changed during its build")
        tools = [Path(environment["GOROOT"]) / "bin/go"]
        tools += [Path(environment["GOTOOLDIR"]) / name for name in ("compile", "asm", "link")]
        self.write("go-reference.json", {"binary_sha256": digest(binary), "sources": before,
            "go_tools": {str(path): digest(path) for path in tools}, "environment": environment,
            "build_info": self.command("go-build-info", ["go", "version", "-m", binary]).decode(),
            "limits": LIMITS})
        return binary

    def replay(self, name, executable, environment=None):
        if not self.tool_valid:
            raise RuntimeError("replay tool identity was not verified")
        if executable is None:
            raise RuntimeError("replay prerequisite executable did not build")
        with tempfile.TemporaryDirectory(prefix="dashboard-http-replay-", dir=ROOT / ".tmp") as directory:
            project = Path(directory)
            copied = project / "rust/app-cases"
            shutil.copytree(BASELINE, copied)
            self.write(name + "-static-assets.json", prepare_static_assets(copied))
            before = {str(path.relative_to(copied)): digest(path)
                      for path in copied.rglob("*") if path.is_file() and path.name != "replay-report.md"}
            build = shlex.join(["bun", str(ROOT / "rust/reference/http-run.mjs"), str(executable), "{port}"])
            try:
                output = self.command(name, [self.tool, "app", "replay", project, "--build", build, "--json"],
                                      timeout=600, env=environment)
                result = json.loads(output)
                if (result.get("total") != REQUESTS or result.get("passed") != REQUESTS
                        or result.get("skipped") != 0 or result.get("failures")
                        or result.get("fallback") is not None):
                    raise ValueError("unchanged 337-request HTTP replay did not pass in full")
            finally:
                # Retain actual differences even when the replay command exits nonzero.
                output = self.stdout(name)
                if output:
                    (self.run.state / (name + "-result.json")).write_bytes(output)
                report = copied / "replay-report.md"
                if report.exists():
                    shutil.copyfile(report, self.run.state / (name + "-report.md"))
                after = {str(path.relative_to(copied)): digest(path)
                         for path in copied.rglob("*") if path.is_file() and path.name != "replay-report.md"}
                if before != after:
                    raise ValueError("replay changed its copied original inputs or expectations")

    def build(self, mode):
        output = self.command(mode + "-build", self.cargo("build", mode, "--lib", "--examples",
                                                                         "--message-format=json"))
        paths = LINUX.artifacts(output, MANIFEST)
        self.write(mode + "-artifacts.json", {key: str(path) for key, path in paths.items()})
        return paths["server"]

    def coverage(self):
        sources, excluded = LINUX.source_scope("dashboard")
        self.write("coverage-source-scope.json", {"sources": [str(path.relative_to(ROOT)) for path in sources],
                                                 "excluded": excluded, "threshold": 90})
        with LINUX.coverage_profile_directory(self.run.state, ROOT / ".tmp") as scratch:
            environment = dict(self.run.env, CARGO_INCREMENTAL="0",
                RUSTC_WORKSPACE_WRAPPER=str(ROOT / "rust/reference/linux-coverage-rustc.py"),
                LLVM_PROFILE_FILE=str(scratch / "%p.profraw"))
            built = self.check("coverage-build", lambda: self.command("coverage-build",
                self.cargo("build", "default", "--lib", "--examples", "--message-format=json"), env=environment))
            tested = self.check("coverage-tests", lambda: self.command("coverage-tests",
                self.cargo("test", "default", "--lib", "--tests", "--no-fail-fast", "--message-format=json"),
                env=environment))
            paths = LINUX.artifacts(built or self.stdout("coverage-build"), MANIFEST)
            paths.update({"test-" + key: value for key, value in
                          LINUX.artifacts(tested or self.stdout("coverage-tests"), MANIFEST).items()})
            self.check("coverage-http-replay", lambda: self.replay("coverage-http-replay", paths.get("server"), environment))
            profiles = sorted(scratch.glob("*.profraw"))
            if not profiles or not paths:
                raise ValueError("coverage requires actual mapped artifacts and fresh process profiles")
            self.write("coverage-profiles.json", [{"name": path.name, "bytes": path.stat().st_size,
                                                   "sha256": digest(path)} for path in profiles])
            sysroot = Path(self.command("coverage-sysroot", ["rustc", "--print", "sysroot"]).decode().strip())
            llvm = sysroot / "lib/rustlib/x86_64-unknown-linux-gnu/bin"
            profile = scratch / "merged.profdata"
            self.command("coverage-merge", [llvm / "llvm-profdata", "merge", "-sparse", *profiles, "-o", profile])
            binaries = sorted(set(paths.values()))
            argv = [llvm / "llvm-cov", "export", "-instr-profile=" + str(profile), binaries[0]]
            for binary in binaries[1:]:
                argv += ["-object", binary]
            raw = self.command("coverage-export", [*argv, *sources])
            (self.run.state / "coverage.json.gz").write_bytes(gzip.compress(raw, mtime=0))
            (self.run.state / "coverage-export.log").unlink()
            argv[1] = "report"
            details = self.command("coverage-functions", [*argv, "--show-functions", "--show-branch-summary=false",
                                  "--show-mcdc-summary=false", "--use-color=false", *sources])
            summary = LINUX.coverage_summary(json.loads(raw), LINUX.function_report(details.decode()), sources, excluded)
            summary.update(objects=list(map(str, binaries)), profile_files=len(profiles))
            summary["llvm"] = self.command("coverage-llvm-version", [llvm / "llvm-cov", "--version"]).decode().strip()
            self.write("coverage-summary.json", summary)
            LINUX.enforce(summary)

    def qualify(self):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        try:
            self.check("host-identity", self.host_identity)
            self.check("replay-tool-identity", self.tool_identity)
            before = self.check("source-before", self.source_identity)
            corpus = self.check("corpus-before", baseline_identity)
            self.write("source-before.json", before)
            self.write("http-corpus-before.json", corpus)
            with tempfile.TemporaryDirectory(prefix="dashboard-go-reference-", dir=ROOT / ".tmp") as directory:
                reference = self.check("fresh-go-reference", lambda: self.fresh_go(Path(directory)))
                self.check("fresh-go-http-replay", lambda: self.replay("fresh-go-http-replay", reference))
                self.check("dashboard-format", lambda: self.command("dashboard-format",
                           self.cargo("fmt", "default", "--all", "--", "--check")))
                for mode in ("default", "plain"):
                    self.check(mode + "-clippy", lambda: self.command(mode + "-clippy",
                        self.cargo("clippy", mode, "--all-targets", "--", "-D", "warnings")))
                    self.check(mode + "-tests", lambda: self.command(mode + "-tests",
                        self.cargo("test", mode, "--no-fail-fast")))
                    server = self.check(mode + "-build", lambda: self.build(mode))
                    self.check(mode + "-http-replay", lambda: self.replay(mode + "-http-replay", server))
                self.check("dashboard-coverage", self.coverage)
            after = self.check("source-after", self.source_identity)
            self.write("source-after.json", after)
            if before is None or before != after or corpus is None or corpus != baseline_identity():
                raise ValueError("published source or original HTTP corpus changed during qualification")
            self.check("qualification-left-source-clean", lambda: self.command("qualification-left-source-clean",
                       ["git", "diff", "--exit-code"]))
        except Exception as error:
            self.failures.append({"name": "qualification", "error": str(error), "type": type(error).__name__})
        finally:
            self.write("dashboard-result.json", {"native_linux_qualification_passed": not self.failures,
                       "failures": self.failures, "phases": self.phases, "commands": self.run.results, "limits": LIMITS})
        return self.failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path, required=True)
    arguments = parser.parse_args()
    failures = Qualification(arguments.evidence, arguments.tool).qualify()
    for failure in failures:
        print(f"{failure['name']}: {failure['error']}")
    raise SystemExit(bool(failures))
