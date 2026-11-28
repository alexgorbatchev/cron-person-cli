"""Migration-only native contracts. Invoke with uv run --no-project python.

No recordings, source-accounting configuration, installed tools or releases change.
The bridge runs in a subprocess so a panic, signal or leaked handle fails a contract.
"""
import argparse
import base64
import ctypes
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
UNITS = ("display", "filelock", "hook", "crontab", "bootstrap")
SUFFIX = ".exe" if os.name == "nt" else ""


def bridge_worker(library):
    lib = ctypes.CDLL(library)
    lib.rust_anything_call.argtypes = (ctypes.c_char_p, ctypes.c_char_p)
    lib.rust_anything_call.restype = ctypes.c_void_p
    lib.rust_anything_free.argtypes = (ctypes.c_void_p,)
    lib.rust_anything_free.restype = None
    for line in sys.stdin:
        call = json.loads(line)
        answer = lib.rust_anything_call(call["fn"].encode(), json.dumps(call["args"]).encode())
        if not answer:
            raise RuntimeError("null bridge reply")
        try:
            print(ctypes.string_at(answer).decode(), flush=True)
        finally:
            lib.rust_anything_free(answer)


class Run:
    def __init__(self, args):
        self.args = args
        self.state = args.evidence.resolve()
        self.state.mkdir(parents=True, exist_ok=True)
        self.env = dict(os.environ)
        # Preserve Windows' provisioned writable temp directory; GetTempPath needs it.
        # Unix fixtures use system temp rather than caller build scratch.
        overrides = ["GOTMPDIR", "GOOS", "GOARCH", "CARGO_BUILD_TARGET"]
        if os.name != "nt":
            overrides += ["TMPDIR", "TMP", "TEMP"]
        for key in overrides:
            self.env.pop(key, None)
        self.env.update(GOPROXY="off", CARGO_NET_OFFLINE="true", GOTOOLCHAIN="local",
                        PYTHONUTF8="1", PYTHONIOENCODING="utf-8")
        self.env.update({key: str(self.binary(name)) for key, name in (
            ("BOOTSTRAP_GO_MAIN", "go-main"), ("BOOTSTRAP_GO_PROBE", "go-probe"),
            ("BOOTSTRAP_FIXTURE_DRIVER", "fixture-driver"))})
        self.results = []
        self.target_dir = Path(self.env.get("CARGO_TARGET_DIR", ROOT / ".cache/native-ci-target")).resolve()
        self.env["CARGO_TARGET_DIR"] = str(self.target_dir)
        self.output = self.target_dir / "debug"
        self.env["BOOTSTRAP_RUST_PROBE"] = str(self.output / ("bootstrap-probe" + SUFFIX))

    def binary(self, name):
        return self.state / (name + SUFFIX)

    def command(self, name, argv, data=None, env=None, timeout=180, cwd=None):
        start = time.monotonic()
        child = subprocess.Popen([str(a) for a in argv], cwd=cwd or ROOT, env=env or self.env,
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 start_new_session=os.name != "nt")
        try:
            out, err = child.communicate(data, timeout=timeout)
            code = child.returncode
        finally:
            # Reap descendants even when their group leader has already exited.
            try:
                self.stop(child)
            finally:
                for stream in (child.stdin, child.stdout, child.stderr):
                    if stream is not None:
                        stream.close()
        result = {"name": name, "argv": [str(a) for a in argv], "cwd": str(cwd or ROOT), "exit": code,
                  "seconds": round(time.monotonic() - start, 3)}
        self.results.append(result)
        (self.state / (name + ".log")).write_bytes(out + b"\n--- stderr ---\n" + err)
        with (self.state / "commands.jsonl").open("a", encoding="utf-8") as log:
            log.write(json.dumps(result) + "\n")
        if code:
            raise RuntimeError(f"{name}: exit {code}; {(out + err)[-4000:]!r}")
        return out

    @staticmethod
    def stop(child):
        if os.name == "nt":
            if child.poll() is None:
                # /T is essential: terminating only cargo/python leaves fixture children alive.
                subprocess.run(["taskkill", "/PID", str(child.pid), "/T", "/F"],
                               capture_output=True, timeout=10, check=False)
                child.wait(timeout=10)
        else:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait(timeout=5)
            # A group leader may exit before a descendant handles TERM.
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

    def identity(self):
        rust = self.command("rust-identity", ["rustc", "-vV"]).decode()
        go = self.command("go-identity", ["go", "env", "GOHOSTOS", "GOHOSTARCH", "GOOS", "GOARCH"]).decode().split()
        machine = platform.machine().lower()
        actual_arch = {"amd64": "X64", "x86_64": "X64", "arm64": "ARM64", "aarch64": "ARM64"}.get(machine)
        if actual_arch != self.args.runner_arch or f"host: {self.args.target}\n" not in rust:
            raise RuntimeError("runner/Python/Rust host mismatch; emulated or cross compilation is not native evidence")
        if go != [self.args.goos, self.args.goarch] * 2:
            raise RuntimeError(f"Go is not native: {go}")
        runner_arch = os.environ.get("RUNNER_ARCH")
        if runner_arch and runner_arch != self.args.runner_arch:
            raise RuntimeError("GitHub runner architecture mismatch")
        identity = {"target": self.args.target, "goos": self.args.goos, "goarch": self.args.goarch,
                    "runner_arch": actual_arch, "rust": rust, "revision":
                    self.command("revision", ["git", "rev-parse", "HEAD"]).decode().strip()}
        identity["coverage_limits"] = {
            "crontab_process": "Unix native API and fresh subprocess comparisons" if os.name != "nt"
                else "not accepted: published process API and fixtures are Unix-only; text API tested",
            "hook_shells": "Unix shells execute when installed; absent shells remain explicit test skips"
                if os.name != "nt" else "generated script bytes tested; Unix shell execution unavailable",
            "release_acceptance": "requires all six native runs on the integrated revision and parent review",
        }
        (self.state / "identity.json").write_text(json.dumps(identity, indent=2) + "\n", encoding="utf-8")

    def prepare(self):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="native-ci-build-", dir=ROOT / ".tmp") as scratch:
            scratch = Path(scratch)
            original = (ROOT / "scripts/dev-bootstrap.go").read_text(encoding="utf-8")
            if original.count("func main()") != 1:
                raise RuntimeError("bootstrap main signature changed")
            (scratch / "original.go").write_text(original.replace("func main()", "func originalMain()"), encoding="utf-8")
            shutil.copyfile(ROOT / "rust/reference/bootstrap/probe.go.txt", scratch / "probe.go")
            shutil.copyfile(ROOT / "rust/reference/native-ci/main.go.txt", scratch / "reference.go")
            env = dict(self.env, GOTMPDIR=str(scratch))
            for name, sources in (
                ("reference", [scratch / "reference.go"]),
                ("go-main", ["scripts/dev-bootstrap.go"]),
                ("go-probe", [scratch / "original.go", scratch / "probe.go"]),
                ("fixture-driver", ["./rust/reference/bootstrap/driver"]),
            ):
                self.command("prepare-" + name, ["go", "build", "-o", self.binary(name), *sources], env=env)

    def cargo(self, unit, mode, verb, *extra):
        argv = ["cargo", verb, "--manifest-path", f"rust/{unit}-rs/Cargo.toml", "--locked", "--offline"]
        if mode == "plain":
            argv.append("--no-default-features")
        return [*argv, *extra]

    def compile_go(self):
        with tempfile.TemporaryDirectory(prefix="native-ci-build-", dir=ROOT / ".tmp") as scratch:
            self.command("compile-go-cli", ["go", "build", "-o", self.binary("cron-person-go"),
                         "./cmd/cron-person"], env=dict(self.env, GOTMPDIR=scratch))

    def lint(self, unit, mode):
        self.command(f"{unit}-{mode}-clippy", self.cargo(unit, mode, "clippy", "--all-targets", "--", "-D", "warnings"))

    def tests(self, unit, mode):
        prefix = f"{unit}-{mode}"
        if unit == "bootstrap" and mode == "default":
            self.command(prefix + "-probes", self.cargo(unit, mode, "build", "--bins"))
        self.command(prefix + "-unit", self.cargo(unit, mode, "test", "--lib", "--bins"))
        targets = {"filelock": ["contracts", "native"], "hook": ["contracts", "native_shells"],
                   "crontab": ["process"] if os.name != "nt" else [],
                   "bootstrap": ["native"] if mode == "default" and os.name != "nt" else []}
        for target in targets.get(unit, []):
            self.command(prefix + "-" + target, self.cargo(unit, mode, "test", "--test", target))
        if unit == "crontab":
            # Stored process goldens are Linux-specific. Fresh native Go below is the oracle.
            self.command(prefix + "-text", self.cargo(unit, mode, "test", "--test", "contracts", "recorded_text_bytes_match_native"))
        if unit == "bootstrap" and mode == "default" and os.name != "nt":
            self.command(prefix + "-adapter", self.cargo(unit, mode, "test", "--test", "process", "actual_bridge_calls_native_implementation"))
        self.command(prefix + "-doc", self.cargo(unit, mode, "test", "--doc"))

    def original_tests(self):
        packages = ["./internal/filelock", "./rust/reference/display", "./rust/reference/filelock", "./rust/reference/hook"]
        if os.name != "nt":
            packages += ["./internal/display", "./internal/hook", "./internal/crontab", "./scripts",
                         "./rust/reference/crontab/...", "./rust/reference/bootstrap/..."]
        self.command("original-go-tests", ["go", "test", "-count=1", "-timeout=120s", *packages], timeout=180)

    def cases(self, unit):
        cases = [json.loads(line) for line in (ROOT / f"rust/{unit}-rs/cases.jsonl").read_text(encoding="utf-8").splitlines()]
        # The expected recorded values are deliberately discarded. The native Go subprocess
        # supplies fresh observations, including that OS's real error text and path rules.
        cases = [{"fn": c["fn"], "args": c["args"]} for c in cases]
        if unit == "display":
            cases = [c for c in cases if c["fn"] in ("PathBytes", "ErrorBytes")]
            homes = [r"C:\Users\native", "C:/Users/native/../native", "C:\\", "C:",
                     r"\\server\share\user", r"\\?\C:\Users\native", r"\??\C:\Users\native", "", "/"]
            for home in homes:
                for value in (home, home + r"\project\file", home + "/project/file", home + "-other/file",
                              "open '" + home + "\\file': denied", home + "\\雪\\file"):
                    for function in ("PathBytes", "ErrorBytes"):
                        cases.append({"fn": function, "args": [base64.b64encode(value.encode()).decode(),
                                     base64.b64encode(home.encode()).decode(), True]})
        if unit == "crontab" and os.name == "nt":
            cases = [c for c in cases if c["fn"] == "Text"]
        return cases

    def compare(self, name, cases, candidate):
        data = "".join(json.dumps(c) + "\n" for c in cases).encode()
        expected = self.command(name + "-go", [self.binary("reference")], data)
        actual = self.command(name + "-rust", candidate, data)
        first = [json.loads(line) for line in expected.splitlines()]
        second = [json.loads(line) for line in actual.splitlines()]
        if len(first) != len(cases) or len(second) != len(cases):
            raise RuntimeError(f"{name}: reply count mismatch")
        failures = [{"case": c, "go": a, "rust": b} for c, a, b in zip(cases, first, second) if a != b]
        result = {"cases": len(cases), "mismatches": len(failures), "first_failures": failures[:10]}
        (self.state / (name + ".json")).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{name}: {len(failures)}/{len(cases)} mismatches; see {name}.json")

    def contracts(self, unit, mode):
        prefix = f"{unit}-{mode}"
        self.command(prefix + "-build", self.cargo(unit, mode, "build", "--lib", "--bins", "--examples"))
        if unit == "bootstrap":
            if mode == "default" and os.name != "nt":
                self.bootstrap_corpus()
            self.bootstrap_contracts(mode)
            return
        if mode == "default":
            library = self.output / ((f"{unit}_rs.dll") if os.name == "nt" else
                                    f"lib{unit}_rs.{'dylib' if sys.platform == 'darwin' else 'so'}")
            self.compare(prefix + "-bridge", self.cases(unit), [sys.executable, __file__, "--bridge", str(library)])
        if unit in ("display", "hook", "crontab"):
            cases = self.cases(unit)
            if unit == "crontab":
                cases = [c for c in cases if c["fn"] == "Text"]
            self.compare(prefix + "-native", cases, [self.output / "examples" / ("native_ci" + SUFFIX)])

    def bootstrap_corpus(self):
        failures = []
        cases = self.cases("bootstrap")
        for index, case in enumerate(cases):
            raw = case["args"][0]
            try:
                is_main = json.loads(raw).get("op") == "main"
            except (ValueError, AttributeError):
                is_main = False
            observations = []
            for language, target in (("go", self.binary("go-main" if is_main else "go-probe")),
                                     ("rust", self.output / ("dev-bootstrap" if is_main else "bootstrap-probe"))):
                env = dict(self.env, BOOTSTRAP_FIXTURE_RUN="1", BOOTSTRAP_TARGET=str(target))
                observations.append(json.loads(self.command(f"bootstrap-corpus-{index}-{language}",
                    [self.binary("fixture-driver")], raw.encode(), env)))
            if observations[0] != observations[1]:
                failures.append({"case": case, "go": observations[0], "rust": observations[1]})
        result = {"cases": len(cases), "mismatches": len(failures), "first_failures": failures[:10]}
        (self.state / "bootstrap-default-corpus.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"bootstrap-default corpus: {len(failures)}/{len(cases)} native process mismatches")

    def bootstrap_contracts(self, mode):
        prefix = f"bootstrap-{mode}"
        native = self.output / "examples" / ("native_ci" + SUFFIX)
        failures = []
        checks = 0
        with tempfile.TemporaryDirectory(prefix="native-ci-bootstrap-") as fixture:
            root = Path(fixture)
            for name in ("commands", "repo", "child"):
                (root / name).mkdir()
            tool = root / "commands" / ("tool" + SUFFIX)
            shutil.copyfile(self.binary("reference"), tool)
            tool.chmod(0o700)
            malformed = root / "commands" / ("malformed" + SUFFIX)
            malformed.write_bytes(b"not an executable\n")
            malformed.chmod(0o700)
            fake = root / "commands" / ("dotfiles" + SUFFIX)
            shutil.copyfile(tool, fake)
            fake.chmod(0o700)
            source = root / "repo" / ("source" + SUFFIX)
            shutil.copyfile(tool, source)
            source.chmod(0o700)
            calls = root / "calls"
            env = dict(self.env, NATIVE_CI_TOOL="1", NATIVE_CI_CALLS=str(calls),
                       NATIVE_CI_DESTINATION=str(root / "fake-override"), NATIVE_CI_STATUS="0",
                       NATIVE_CI_STDOUT="2076657273696f6e0d0a",
                       NATIVE_CI_STDERR="", PATH=str(tool.parent), PATHEXT=".COM;.EXE;.BAT;.CMD")
            scenarios = [("absolute", str(tool), "", [], {}),
                         ("invalid-format", str(malformed), "", [], {}),
                         ("child-cwd", str(tool), str(root / "child"), ["a b", 'quote"\\', "雪"], {}),
                         ("lookup", "tool", "", [], {}),
                         ("missing", "missing-native-ci", "", [], {}),
                         ("missing-path", str(root / "missing"), "", [], {}),
                         ("bad-cwd", str(tool), str(root / "missing-dir"), [], {}),
                         ("empty", "", "", [], {}),
                         ("stderr", str(tool), "", [], {"NATIVE_CI_STATUS": "23", "NATIVE_CI_STDERR": "206661696c65640d0a"}),
                         ("stderr-pressure", str(tool), "", [], {"NATIVE_CI_STATUS": "7", "NATIVE_CI_STDERR_BYTES": "65537"})]
            if os.name == "nt":
                implicit = root / "implicit.exe"
                shutil.copyfile(tool, implicit)
                custom = root / "commands" / "custom.native-ci"
                shutil.copyfile(tool, custom)
                env = {key: value for key, value in env.items()
                       if key.casefold() != "nodefaultcurrentdirectoryinexepath"}
                scenarios += [("explicit-exe", "tool.exe", "", [], {}),
                              ("missing-drive-path", r"C:\native-ci-absent\tool.exe", "", [], {}),
                              ("custom-extension", "custom", "", [], {"PATHEXT": "NATIVE-CI"}),
                              ("implicit-current-directory", "implicit", "", [], {}),
                              ("implicit-permitted", "implicit", "", [], {"GODEBUG": "execerrdot=0"}),
                              ("implicit-same-explicit", "implicit", "", [], {"PATH": str(root)}),
                              ("implicit-suppressed-empty", "implicit", "", [], {"NoDefaultCurrentDirectoryInExePath": ""})]
            for label, executable, directory, arguments, extra in scenarios:
                request = {"Op": "command", "Directory": directory, "Executable": executable,
                           "Args": arguments, "Source": "", "Dotfiles": "", "RemoveCwd": False}
                case_env = dict(env, **extra)
                go = self.command(prefix + "-" + label + "-go", [self.binary("go-probe")], json.dumps(request).encode(), case_env, cwd=root)
                rust = self.command(prefix + "-" + label + "-rust", [native, "command", directory, executable, *arguments], env=case_env, cwd=root)
                if json.loads(go) != json.loads(rust):
                    failures.append({"case": label, "go": json.loads(go), "rust": json.loads(rust)})
                checks += 1
            # The fake dotfiles records the actual registration argv and never invokes an override.
            request = {"Op": "bootstrap", "Source": str(source), "Dotfiles": str(root / "repo")}
            observations = []
            for language, argv, data in (
                ("go", [self.binary("go-probe")], json.dumps(request).encode()),
                ("rust", [native, "bootstrap", source, root / "repo"], None),
            ):
                calls.unlink(missing_ok=True)
                reply = json.loads(self.command(prefix + "-register-" + language, argv, data, env))
                effects = calls.read_bytes() if calls.exists() else b""
                observations.append((reply, effects.decode()))
            if observations[0] != observations[1]:
                failures.append({"case": "registration-argv-and-effects", "go": observations[0], "rust": observations[1]})
            checks += 1
        result = {"cases": checks, "mismatches": len(failures), "failures": failures}
        (self.state / (prefix + "-process.json")).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{prefix}: {len(failures)}/{checks} native process mismatches")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--phase", choices=("identity", "prepare", "lint", "test", "contracts", "compile"), required=True)
    parser.add_argument("--target", default=os.environ.get("NATIVE_CI_TARGET"))
    parser.add_argument("--goos", default=os.environ.get("NATIVE_CI_GOOS"))
    parser.add_argument("--goarch", default=os.environ.get("NATIVE_CI_GOARCH"))
    parser.add_argument("--runner-arch", choices=("X64", "ARM64"), default=os.environ.get("NATIVE_CI_RUNNER_ARCH"))
    parser.add_argument("--evidence", type=Path, default=os.environ.get("NATIVE_CI_EVIDENCE"))
    parser.add_argument("--unit", choices=UNITS, action="append")
    parser.add_argument("--feature", choices=("default", "plain"), action="append")
    args = parser.parse_args()
    if not all((args.target, args.goos, args.goarch, args.runner_arch, args.evidence)):
        parser.error("supply target, goos, goarch, runner-arch and evidence through flags or NATIVE_CI_* environment")
    run = Run(args)
    failures = []
    run.identity()
    if args.phase == "identity":
        return 0
    if args.phase == "prepare":
        run.prepare()
        return 0
    jobs = []
    if args.phase == "test":
        jobs.append(("original-go", run.original_tests))
    if args.phase == "compile":
        jobs.append(("go-cli", run.compile_go))
    for unit in args.unit or UNITS:
        for mode in args.feature or ("default", "plain"):
            if args.phase == "test":
                job = lambda unit=unit, mode=mode: run.tests(unit, mode)
            elif args.phase == "lint":
                job = lambda unit=unit, mode=mode: run.lint(unit, mode)
            elif args.phase == "contracts":
                job = lambda unit=unit, mode=mode: run.contracts(unit, mode)
            else:
                job = lambda unit=unit, mode=mode: run.command(f"{unit}-{mode}-compile", run.cargo(unit, mode, "build", "--lib", "--bins", "--examples"))
            jobs.append((f"{unit}-{mode}", job))
    for name, job in jobs:
        try:
            job()
            print(f"PASS {args.phase} {name}", flush=True)
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            failures.append({"name": name, "error": str(error)})
            print(f"FAIL {args.phase} {name}: {error}", flush=True)
    report = {"phase": args.phase, "target": args.target, "failures": failures, "commands": len(run.results)}
    (run.state / (args.phase + ".json")).write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return int(bool(failures))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--bridge":
        bridge_worker(sys.argv[2])
    else:
        sys.exit(main())
