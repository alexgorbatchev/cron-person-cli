"""Migration-only native contracts. Invoke with uv run --no-project python.

No recordings, source-accounting configuration, installed tools or releases change.
The bridge runs in a subprocess so a panic, signal or leaked handle fails a contract.
"""
import argparse
import base64
import ctypes
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import tomllib

ROOT = Path(__file__).resolve().parents[2]
FOUNDATIONS = ("display", "filelock", "hook", "crontab", "bootstrap")
ADDED = ("cronrc", "config", "history", "store", "runner", "hook-export", "crontab-sync")
UNITS = (*FOUNDATIONS, *ADDED)
SUFFIX = ".exe" if os.name == "nt" else ""
PROBES = {"bootstrap": "BOOTSTRAP_RUST_PROBE", "history": "HISTORY_RUST_PROBE",
          "runner": "RUNNER_PROBE", "store": "CRON_PERSON_STORE_PROBE"}


def feature_modes(unit):
    manifest = tomllib.loads((ROOT / f"rust/{unit}-rs/Cargo.toml").read_text())
    return ("default", "plain") if "bridge" in manifest.get("features", {}) else ("plain",)


def records(data):
    # JSONL uses LF only. str.splitlines also splits legal Unicode inside strings.
    if isinstance(data, bytes):
        data = data.decode("utf-8")
    return [json.loads(line) for line in data.split("\n") if line.strip()]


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
        for unit, variable in PROBES.items():
            self.env[variable] = str(self.output / "examples" / (unit + "-probe" + SUFFIX))

    def binary(self, name):
        return self.state / (name + SUFFIX)

    @contextmanager
    def child(self, argv, cwd=None, env=None):
        """Own interactive holders/followers, including failed reads and assertions."""
        child = subprocess.Popen([str(a) for a in argv], cwd=cwd or ROOT, env=env or self.env,
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 start_new_session=os.name != "nt")
        try:
            yield child
        finally:
            try:
                self.stop(child)
            finally:
                for stream in (child.stdin, child.stdout, child.stderr):
                    stream.close()

    @staticmethod
    def reply(child, request=None, timeout=10):
        if request is not None:
            child.stdin.write((json.dumps(request) + "\n").encode())
            child.stdin.flush()
        # Portable bounded pipe read (select does not support Windows pipes).
        result = []
        def read():
            try:
                result.append(child.stdout.readline())
            except (OSError, ValueError) as error:
                result.append(error)
        reader = threading.Thread(target=read, daemon=True)
        reader.start()
        reader.join(timeout)
        if reader.is_alive():
            Run.stop(child)
            reader.join(5)
            raise TimeoutError("native probe reply timed out")
        if not result or isinstance(result[0], Exception) or not result[0]:
            raise RuntimeError(f"native probe closed without a reply: {result}")
        return json.loads(result[0])

    def command(self, name, argv, data=None, env=None, timeout=180, cwd=None):
        start = time.monotonic()
        child = subprocess.Popen([str(a) for a in argv], cwd=cwd or ROOT, env=env or self.env,
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 start_new_session=os.name != "nt")
        timed_out = None
        try:
            out, err = child.communicate(data, timeout=timeout)
        except subprocess.TimeoutExpired as error:
            timed_out = error
            out, err = error.output or b"", error.stderr or b""
        finally:
            # Reap descendants even when their group leader has already exited.
            try:
                self.stop(child)
                if timed_out is not None:
                    # Windows' TimeoutExpired carries no captured bytes while its
                    # pipe reader threads are alive. Drain after stopping the tree;
                    # communicate returns the complete output, including any prefix.
                    try:
                        out, err = child.communicate(timeout=5)
                    except subprocess.TimeoutExpired as cleanup_error:
                        out = cleanup_error.output or out
                        err = cleanup_error.stderr or err
                        timed_out.add_note("pipe readers did not finish after process cleanup")
            finally:
                for stream in (child.stdin, child.stdout, child.stderr):
                    if stream is not None:
                        stream.close()
        result = {"name": name, "argv": [str(a) for a in argv], "cwd": str(cwd or ROOT), "exit": child.returncode,
                  "seconds": round(time.monotonic() - start, 3)}
        if timed_out is not None:
            result["timeout_seconds"] = timeout
        self.results.append(result)
        (self.state / (name + ".log")).write_bytes(out + b"\n--- stderr ---\n" + err)
        with (self.state / "commands.jsonl").open("a", encoding="utf-8") as log:
            log.write(json.dumps(result) + "\n")
        if timed_out is not None:
            raise timed_out
        if child.returncode:
            raise RuntimeError(f"{name}: exit {child.returncode}; {(out + err)[-4000:]!r}")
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
            def signal_group(sig):
                deadline = time.monotonic() + 2
                while True:
                    try:
                        os.killpg(child.pid, sig)
                        return
                    except ProcessLookupError:
                        return
                    except PermissionError:
                        # Darwin can report EPERM while the last group member is
                        # exiting. Wait for our leader, then retry within a bound.
                        # An inaccessible group that remains alive must still fail.
                        if time.monotonic() >= deadline:
                            raise
                        try:
                            child.wait(timeout=0.02)
                        except subprocess.TimeoutExpired:
                            pass
                        time.sleep(0.01)
            child.poll()
            signal_group(signal.SIGTERM)
            try:
                child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                signal_group(signal.SIGKILL)
                child.wait(timeout=5)
            # A group leader may exit before a descendant handles TERM.
            signal_group(signal.SIGKILL)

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
                else "Windows native PE/batch image, argv and stdin subprocess comparisons in both feature modes",
            "hook_shells": "Unix shells execute when installed; absent shells remain explicit test skips"
                if os.name != "nt" else "generated script bytes tested; Unix shell execution unavailable",
            "release_acceptance": "requires all six native runs on the integrated revision and parent review",
            "runner": "portable direct execution, cancellation, history and descendant cleanup; Unix-only existing tests remain explicit",
            "history": "portable cross-reader/writer OS-lock, follow/cancellation, abandonment and retention contracts",
            "store_bridge": "published FFI bridge and genuine native fixture adapter tested independently; debug test helper follows the compiled Cargo target directory and target executable suffix",
            "crontab_sync": "Unix system-crontab/lock contracts; portable preview API on every host" if os.name != "nt"
                else "portable preview and real OS-lock/lookup-error sync/uninstall tests; successful Windows system updates are not covered by those failure-path tests",
        }
        (self.state / "identity.json").write_text(json.dumps(identity, indent=2) + "\n", encoding="utf-8")

    def prepare_reference(self):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="native-ci-reference-", dir=ROOT / ".tmp") as scratch:
            source = Path(scratch) / "reference.go"
            shutil.copyfile(ROOT / "rust/reference/native-ci/main.go.txt", source)
            self.command("prepare-reference", ["go", "build", "-o", self.binary("reference"), source],
                         env=dict(self.env, GOTMPDIR=scratch))

    def prepare(self):
        self.prepare_reference()
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="native-ci-build-", dir=ROOT / ".tmp") as scratch:
            scratch = Path(scratch)
            original = (ROOT / "scripts/dev-bootstrap.go").read_text(encoding="utf-8")
            if original.count("func main()") != 1:
                raise RuntimeError("bootstrap main signature changed")
            (scratch / "original.go").write_text(original.replace("func main()", "func originalMain()"), encoding="utf-8")
            shutil.copyfile(ROOT / "rust/reference/bootstrap/probe.go.txt", scratch / "probe.go")
            env = dict(self.env, GOTMPDIR=str(scratch))
            for name, sources in (
                ("go-main", ["scripts/dev-bootstrap.go"]),
                ("go-probe", [scratch / "original.go", scratch / "probe.go"]),
                ("fixture-driver", ["./rust/reference/bootstrap/driver"]),
                ("history-native", ["./rust/reference/history-native"]),
                ("runner-native", ["./rust/reference/runner-native"]),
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
        if unit in PROBES:
            self.command(prefix + "-probes", self.cargo(unit, mode, "build", "--bins", "--examples"))
        self.command(prefix + "-unit", self.cargo(unit, mode, "test", "--lib", "--bins"))
        # Source owns platform guards. Discover every integration target so adding
        # a real contract cannot silently omit it from development or native CI.
        for path in sorted((ROOT / f"rust/{unit}-rs/tests").glob("*.rs")):
            target = path.stem
            environment = None
            if unit == "store" and target == "native":
                environment = dict(self.env, CRON_PERSON_STORE_NATIVE_REPORT=str(
                    self.state / (prefix + "-native-process.json")))
            if unit == "crontab-sync" and target == "replay" and self.args.goos == "darwin":
                if not self.binary("reference").is_file():
                    self.prepare_reference()
                cases = records((ROOT / "rust/crontab-sync-rs/cases.jsonl").read_bytes())
                requests = [{"unit": unit, "fn": case["fn"], "args": case["args"]} for case in cases]
                data = b"".join((json.dumps(case) + "\n").encode() for case in requests)
                observed = records(self.command(prefix + "-fresh-go", [self.binary("reference")], data))
                if len(observed) != len(cases) or any(set(reply) not in ({"ok"}, {"error"})
                                                     for reply in observed):
                    raise RuntimeError("native sync original reply count or shape mismatch")
                expected = self.state / (prefix + "-fresh-go.jsonl")
                expected.write_text("".join(json.dumps({"fn": case["fn"], "args": case["args"],
                                                       **reply}) + "\n"
                                            for case, reply in zip(cases, observed)), encoding="utf-8")
                environment = dict(self.env, CRON_PERSON_SYNC_GO_CASES=str(expected))
            output = self.command(prefix + "-" + target,
                                  self.cargo(unit, mode, "test", "--test", target),
                                  env=environment)
            if target == "windows_fixture_modes" and os.name == "nt":
                summaries = re.findall(
                    rb"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;",
                    output, re.MULTILINE)
                if summaries != [(b"3", b"0", b"0")]:
                    raise RuntimeError("Windows Store fixture regressions require three executed passes")
        self.command(prefix + "-doc", self.cargo(unit, mode, "test", "--doc"))

    def original_tests(self):
        packages = ["./internal/filelock", "./rust/reference/display", "./rust/reference/filelock", "./rust/reference/hook"]
        packages += ["./internal/config", "./internal/cronrc"]
        if os.name != "nt":
            packages += ["./internal/display", "./internal/hook", "./internal/crontab", "./scripts",
                         "./rust/reference/crontab/...", "./rust/reference/bootstrap/...", "./internal/history"]
        self.command("original-go-tests", ["go", "test", "-count=1", "-timeout=120s", *packages], timeout=180)

    def cases(self, unit):
        cases = records((ROOT / f"rust/{unit}-rs/cases.jsonl").read_bytes())
        # The expected recorded values are deliberately discarded. The native Go subprocess
        # supplies fresh observations, including that OS's real error text and path rules.
        cases = [{"fn": c["fn"], "args": c["args"], **({"unit": unit} if unit in ADDED else {})} for c in cases]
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

    def compare(self, name, cases, candidate, unit=None):
        data = "".join(json.dumps(c) + "\n" for c in cases).encode()
        expected = self.command(name + "-go", [self.binary("reference")], data)
        actual = self.command(name + "-rust", candidate, data)
        first, second = records(expected), records(actual)
        if len(first) != len(cases) or len(second) != len(cases):
            raise RuntimeError(f"{name}: reply count mismatch")
        approvals = []
        if unit in ("cronrc", "store", "runner", "hook-export"):
            approvals = records((ROOT / f"rust/{unit}-rs/known-diffs.jsonl").read_bytes())
            approvals += [entry for entry in records((ROOT / "rust/reference/native-ci-known-diffs.jsonl").read_bytes())
                          if entry["unit"] == unit and entry["goos"] == self.args.goos]
        failures, accepted = [], []
        for case, go, rust in zip(cases, first, second):
            if go == rust:
                continue
            exact = next((a for a in approvals if a["fn"] == case["fn"] and a["args"] == case["args"]
                          and a["actual"] == rust), None)
            observation = {"case": case, "go": go, "rust": rust}
            if exact is None:
                failures.append(observation)
            else:
                accepted.append(dict(observation, reason=exact["reason"]))
        result = {"cases": len(cases), "exact": len(cases) - len(failures) - len(accepted),
                  "approved_differences": len(accepted), "accepted": accepted,
                  "mismatches": len(failures), "first_failures": failures[:10], "failures": failures}
        (self.state / (name + ".json")).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{name}: {len(failures)}/{len(cases)} mismatches; see {name}.json")

    def contracts(self, unit, mode):
        prefix = f"{unit}-{mode}"
        self.command(prefix + "-build", self.cargo(unit, mode, "build", "--lib", "--bins", "--examples"))
        if unit == "bootstrap":
            if os.name != "nt":
                self.bootstrap_corpus()
            self.bootstrap_contracts(mode)
            return
        jobs = []
        if mode == "default" and "default" in feature_modes(unit):
            stem = unit.replace("-", "_") + "_rs"
            library = self.output / ((f"{stem}.dll") if os.name == "nt" else
                                    f"lib{stem}.{'dylib' if sys.platform == 'darwin' else 'so'}")
            jobs.append(("bridge", lambda: self.compare(prefix + "-bridge", self.cases(unit),
                         [sys.executable, __file__, "--bridge", str(library)], unit)))
        if unit in ("display", "hook", "crontab"):
            cases = self.cases(unit)
            if unit == "crontab":
                cases = [c for c in cases if c["fn"] == "Text"]
            jobs.append(("native", lambda: self.compare(prefix + "-native", cases, [self.output / "examples" / ("native_ci" + SUFFIX)])))
        if unit == "crontab" and os.name == "nt":
            jobs.append(("windows-process", lambda: self.crontab_windows_contracts(mode)))
        if unit in ("cronrc", "config", "store"):
            jobs.append(("native", lambda: self.compare(prefix + "-native", self.cases(unit), [self.output / "examples" / ("native_ci" + SUFFIX)], unit)))
        if unit == "history":
            jobs.append(("lifecycle", lambda: self.history_contracts(mode)))
        if unit == "runner":
            jobs.append(("process", lambda: self.runner_contracts(mode)))
        if unit in ("hook-export", "crontab-sync"):
            jobs.append(("direct", lambda: self.directory_contracts(unit, mode)))
        failures = []
        for route, job in jobs:
            try:
                job()
            except (RuntimeError, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
                failures.append({"route": route, "error": str(error)})
        (self.state / (prefix + "-routes.json")).write_text(json.dumps({"failures": failures}, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{prefix}: failed contract routes: {failures}")

    def crontab_windows_contracts(self, mode):
        """Compare actual PE and batch processes without hiding argv or stdin bytes."""
        prefix = f"crontab-{mode}-windows-process"
        failures, checks = [], 0
        with tempfile.TemporaryDirectory(prefix="native-ci-crontab-") as fixture:
            root = Path(fixture)
            commands = root / "commands"
            commands.mkdir()
            pe = root / "tool.exe"
            shutil.copyfile(self.binary("reference"), pe)
            observed_files = {name: root / name for name in ("calls", "argv", "stdin")}
            env = dict(self.env, NATIVE_CI_STATUS="0", NATIVE_CI_STDOUT="6f75740d0a",
                       NATIVE_CI_STDERR="6572720d0a", NATIVE_CI_PE=str(pe),
                       NATIVE_CI_CALLS=str(observed_files["calls"]),
                       NATIVE_CI_ARGV_FILE=str(observed_files["argv"]),
                       NATIVE_CI_STDIN_FILE=str(observed_files["stdin"]))
            env.pop("NATIVE_CI_TOOL", None)
            script = ('@echo off\r\n> "%NATIVE_CI_CALLS%" echo %0\r\n'
                      '>> "%NATIVE_CI_CALLS%" echo %*\r\n'
                      '"%NATIVE_CI_PE%" %*\r\nexit /b %ERRORLEVEL%\r\n')
            for extension, kind in (("exe", "pe"), ("bat", "batch"), ("cmd", "batch"),
                                    ("bat", "pe"), ("cmd", "pe")):
                executable = commands / ("crontab." + extension)
                if kind == "batch":
                    executable.write_bytes(script.encode())
                else:
                    shutil.copyfile(pe, executable)
                try:
                    for operation in ("read", "write"):
                        outcomes = []
                        case = {"fn": "NativeSystem", "args": [operation, str(commands), "696e0070ff75740d0a"]}
                        payload = (json.dumps(case) + "\n").encode()
                        for language, probe in (("go", self.binary("reference")),
                                                ("rust", self.output / "examples" / ("native_ci" + SUFFIX))):
                            for path in observed_files.values():
                                path.unlink(missing_ok=True)
                            answer = records(self.command(f"{prefix}-{extension}-{kind}-{operation}-{language}",
                                                          [probe], payload, env))
                            if len(answer) != 1:
                                raise RuntimeError("crontab native process reply count mismatch")
                            outcomes.append({"reply": answer[0], "files": {
                                name: path.read_bytes().hex() if path.exists() else None
                                for name, path in observed_files.items()}})
                        checks += 1
                        if outcomes[0] != outcomes[1]:
                            failures.append({"case": case, "extension": extension, "kind": kind,
                                             "go": outcomes[0], "rust": outcomes[1]})
                finally:
                    executable.unlink()
        (self.state / (prefix + ".json")).write_text(json.dumps({
            "cases": checks, "mismatches": len(failures), "failures": failures}, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{prefix}: {len(failures)}/{checks} native process mismatches")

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
                                     ("rust", self.output / ("dev-bootstrap" + SUFFIX) if is_main else Path(self.env["BOOTSTRAP_RUST_PROBE"]))):
                env = dict(self.env, BOOTSTRAP_FIXTURE_RUN="1", BOOTSTRAP_TARGET=str(target))
                observations.append(json.loads(self.command(f"bootstrap-corpus-{index}-{language}",
                    [self.binary("fixture-driver")], raw.encode(), env)))
            if observations[0] != observations[1]:
                failures.append({"case": case, "go": observations[0], "rust": observations[1]})
        result = {"cases": len(cases), "mismatches": len(failures), "first_failures": failures[:10]}
        (self.state / "bootstrap-default-corpus.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"bootstrap-default corpus: {len(failures)}/{len(cases)} native process mismatches")

    def history_root_contracts(self, mode, probes):
        """Compare actual root errors without changing a regular-file fixture."""
        prefix = f"history-{mode}-roots"
        observed, failures = [], []
        run_id = "20200101T000000.000000Z-missing"
        with tempfile.TemporaryDirectory(prefix="native-ci-history-roots-") as fixture:
            root = Path(fixture)
            file = root / "root-as-file"
            sentinel = b"history root must remain a regular file\x00\xff\n"
            file.write_bytes(sentinel)
            for name, path in (("file", file), ("missing", root / "absent")):
                for operation, args in (("list", []), ("get", [run_id])):
                    replies = {language: json.loads(self.command(
                        f"{prefix}-{name}-{operation}-{language}",
                        [probe, operation, path, *args], timeout=15))
                        for language, probe in probes.items()}
                    case = {"root": name, "operation": operation, "replies": replies}
                    observed.append(case)
                    if replies["go"] != replies["rust"]:
                        failures.append(case)
                    # Go's Windows ENOTDIR is ERROR_PATH_NOT_FOUND, hence missing.
                    missing = name == "missing" or getattr(
                        self.args, "goos", "windows" if os.name == "nt" else None) == "windows"
                    original = replies["go"]
                    if missing:
                        valid = (original == [] if operation == "list" else
                                 isinstance(original, dict) and original.get("not_found") is True)
                    else:
                        valid = (isinstance(original, dict) and original.get("not_found") is False
                                 and original.get("error", "").startswith("reading history: "))
                    if not valid:
                        failures.append({"case": case, "error": "unexpected original root classification"})
            if file.read_bytes() != sentinel or not file.is_file() or (root / "absent").exists():
                failures.append({"error": "history consumers changed the root fixtures"})
        (self.state / (prefix + ".json")).write_text(json.dumps({
            "cases": len(observed), "mismatches": len(failures),
            "observations": observed, "failures": failures}, indent=2) + "\n", encoding="utf-8")
        if failures:
            raise RuntimeError(f"{prefix}: {len(failures)} root contract failures")
        return len(observed)

    def history_contracts(self, mode):
        prefix = f"history-{mode}-lifecycle"
        probes = {"go": self.binary("history-native"),
                  "rust": self.output / "examples" / ("native_ci" + SUFFIX)}
        checks = self.history_root_contracts(mode, probes)
        def same(label, root, *args):
            nonlocal checks
            replies = [json.loads(self.command(f"{prefix}-{checks}-{label}-{language}",
                       [probe, args[0], root, *args[1:]], timeout=15)) for language, probe in probes.items()]
            if replies[0] != replies[1]:
                raise RuntimeError(f"{prefix} {label}: {replies}")
            checks += 1
            return replies[0]
        with tempfile.TemporaryDirectory(prefix="native-ci-history-") as fixture:
            for language, probe in probes.items():
                root = Path(fixture) / language
                options = json.dumps({"Dir": str(root), "Command": "native contract", "Trigger": "manual"})
                with self.child([probe, "hold", root, options]) as holder:
                    run_id = self.reply(holder)["id"]
                    active = same("active-lock", root, "get", run_id)
                    if active["status"] != "running":
                        raise RuntimeError(f"{prefix}: recording has no live OS lock: {active}")
                    for stream, payload in (("out", b"first\n"), ("err", b"second\n")):
                        if self.reply(holder, {"Op": stream, "Data": base64.b64encode(payload).decode()}) != len(payload):
                            raise RuntimeError("history write lost bytes")
                    self.reply(holder, {"Op": "warn", "Message": "native warning"})
                    same("tail", root, "tail", run_id, "1")
                    deadline = same("follow-cancellation", root, "follow", run_id, "0", "30")
                    if "error" not in deadline:
                        raise RuntimeError("history follow ignored its deadline")
                    same("retain-active", root, "prune", "1", "1", "2099-01-01T00:00:00Z")
                    if same("retained-lock", root, "get", run_id)["status"] != "running":
                        raise RuntimeError("history prune removed an active recording")
                    with self.child([probes["go"], "follow", root, run_id, "0", "5000"]) as go_follow, \
                         self.child([probes["rust"], "follow", root, run_id, "0", "5000"]) as rust_follow:
                        self.reply(holder, {"Op": "finish", "Code": 0})
                        observed = [self.reply(follower) for follower in (go_follow, rust_follow)]
                        if observed[0] != observed[1] or "error" in observed[0]:
                            raise RuntimeError(f"history live follow: {observed}")
                        checks += 1
                    holder.wait(timeout=5)
                same("finished", root, "get", run_id)
                with self.child([probe, "hold", root, options]) as holder:
                    abandoned = self.reply(holder)["id"]
                    holder.stdin.write(b'{"Op":"abandon"}\n')
                    holder.stdin.flush()
                    holder.wait(timeout=5)
                if same("abandoned-lock", root, "get", abandoned)["status"] != "interrupted":
                    raise RuntimeError("history liveness did not follow OS-lock release")
                same("prune-finished", root, "prune", "1", "1", "2099-01-01T00:00:00Z")
                retained = same("pruned-list", root, "list")
                if len(retained) != 1 or retained[0]["id"] != abandoned:
                    raise RuntimeError("history retention did not preserve exactly the newest run")
        (self.state / (prefix + ".json")).write_text(json.dumps({"cases": checks, "mismatches": 0}) + "\n", encoding="utf-8")

    def directory_contracts(self, unit, mode):
        prefix = f"{unit}-{mode}-direct"
        with tempfile.TemporaryDirectory(prefix="native-ci-directory-") as fixture:
            root = Path(fixture)
            project = root / "project 雪"
            project.mkdir()
            cronrc = project / ".cronrc"
            cronrc.write_text("@daily printf 'native%contract'\n", encoding="utf-8")
            args = [str(root / "allowed.json"), str(project), "preview", str(root / "cron-person"),
                    str(root / "config.json"), False, str(root)]
            candidate = [self.output / "examples" / ("native_ci" + SUFFIX)]
            def compare(label):
                cases = [{"unit": unit, "fn": "Native", "args": [*args[:5], agent, args[6]]}
                         for agent in (False, True)]
                self.compare(prefix + "-" + label, cases, candidate)
            compare("unauthorized")
            allow = {"unit": "crontab-sync", "fn": "Native", "args": [*args[:2], "allow", *args[3:]]}
            observed = records(self.command(prefix + "-authorize", [self.binary("reference")],
                               (json.dumps(allow) + "\n").encode()))
            if observed != [{"ok": "true"}]:
                raise RuntimeError(f"native authorization fixture failed: {observed}")
            compare("authorized")
            cronrc.write_text("@hourly printf changed\n", encoding="utf-8")
            compare("changed")

    def lock_available(self, path):
        request = {"fn": "NativeTryLock", "args": [str(path)]}
        reply = records(self.command("lock-" + path.name, [self.binary("reference")],
                        (json.dumps(request) + "\n").encode()))
        if reply not in ([{"ok": "true"}], [{"ok": "false"}]):
            raise RuntimeError(f"native lock check failed: {reply}")
        return reply == [{"ok": "true"}]

    def runner_contracts(self, mode):
        prefix = f"runner-{mode}-direct"
        probes = {"go": self.binary("runner-native"),
                  "rust": self.output / "examples" / ("native_ci" + SUFFIX)}
        checks = 0
        for scenario in ("success", "cancel-descendants"):
            outcomes = []
            for language, probe in probes.items():
                with tempfile.TemporaryDirectory(prefix="native-ci-runner-") as fixture:
                    root = Path(fixture)
                    tool = root / ("shell" + SUFFIX)
                    shutil.copyfile(self.binary("reference"), tool)
                    tool.chmod(0o700)
                    (root / ".cronrc").write_text(f"SHELL={tool}\n@daily true\n", encoding="utf-8")
                    allow = {"unit": "crontab-sync", "fn": "Native", "args": [str(root / "allowed.json"), str(root), "allow"]}
                    answer = records(self.command(prefix + "-allow", [self.binary("reference")], (json.dumps(allow) + "\n").encode()))
                    if answer != [{"ok": "true"}]:
                        raise RuntimeError(f"runner authorization failed: {answer}")
                    task_env = dict(self.env, NATIVE_CI_TOOL="1", NATIVE_CI_STATUS="0", NATIVE_CI_STDOUT="6f75740a",
                                    NATIVE_CI_STDERR="6572720a", NATIVE_CI_READY=str(root / "ready"),
                                    NATIVE_CI_LOCK=str(root / "lease"), NATIVE_CI_SLEEP_MS="0" if scenario == "success" else "8000",
                                    NATIVE_CI_DESCENDANT="0" if scenario == "success" else "1")
                    argv = [probe, root, "native task", "20ms" if language == "go" else "20"]
                    with self.child(argv, env=task_env) as process:
                        try:
                            if scenario != "success":
                                until = time.monotonic() + 5
                                while not (root / "ready.child").exists():
                                    if process.poll() is not None or time.monotonic() > until:
                                        raise RuntimeError("runner task/descendant did not become ready")
                                    time.sleep(0.01)
                                if self.lock_available(root / "lease") or self.lock_available(root / "lease.child"):
                                    raise RuntimeError("runner fixture has no live process leases")
                                (root / "cancel").touch()
                            out, err = process.communicate(timeout=15)
                            if process.returncode:
                                raise RuntimeError(f"runner probe failed: {err!r}")
                            observed = json.loads(out)
                        finally:
                            (root / "cancel").touch()
                            if process.poll() is None:
                                process.communicate(timeout=15)
                    # OS leases prove the task and descendant are dead without PID probing.
                    for lease in ("lease", "lease.child") if scenario != "success" else ("lease",):
                        if not self.lock_available(root / lease):
                            raise RuntimeError(f"runner leaked live descendant: {lease}")
                    run = json.loads(self.command(prefix + "-history", [self.binary("history-native"), "get", root / "runs", observed["id"]]))
                    # IDs, paths and wall-clock timestamps differ between independent executions.
                    # All process outcome/error/output and persisted history fields below remain exact.
                    outcomes.append({"out": observed["out"], "err": observed["err"], "error": observed["error"].replace(str(root), "$ROOT"),
                                     "status": run["status"], "exit_code": run.get("exit_code"),
                                     "history_error": run.get("error", "").replace(str(root), "$ROOT"),
                                     "truncated": run.get("truncated", False), "warnings": run.get("warnings")})
            if outcomes[0] != outcomes[1]:
                raise RuntimeError(f"{prefix} {scenario}: {outcomes}")
            checks += 1
        (self.state / (prefix + ".json")).write_text(json.dumps({"cases": checks, "mismatches": 0}) + "\n", encoding="utf-8")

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
        for mode in args.feature or feature_modes(unit):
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
        except (RuntimeError, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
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
