"""Hosted-only qualification of the actual project lift; no generated oracle."""

import argparse
import ctypes
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib


ROOT = Path(__file__).resolve().parents[2]
CASES = 556
APPROVED = 18
CORPUS_SHA = "4894f7e9c6c23de0e0844f4d09664e1fcf3154ee1facbfc5d8d7157f63169fa2"
CONFIG_SHA = "18e971c7260102cfd4ddbf33bffa6f6e6dd155a385792277aa84116ccb5989b6"
POLICY_SHA = "070b1a941d540bc0fcc202e93b5424b7388c89a8cd9723a7d9b12bcadab68950"
UPSTREAM = "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b"
TOOLCHAIN = "1.100.0-x86_64-unknown-linux-gnu"
PERSISTENT_MARKER = "CLI replay: 538 exact passes + 18 exact approved envelopes = 556; no skipped cases"
HARD_OUT = b"\x00actual-cli-hard-kill-stdout\xff\n"
HARD_ERR = b"\xffactual-cli-hard-kill-stderr\x00\n"
KILL_GRACE_NS = 12_000_000_000


def source_inputs(root):
    assets = tuple(path.relative_to(root).as_posix()
                   for path in sorted((root / "cmd/cron-person/dashboard-assets").rglob("*"))
                   if path.is_file())
    if "cmd/cron-person/dashboard-assets/index.html" not in assets:
        raise ValueError("dashboard index is absent from compile inputs")
    return (*assets, "rust/reference/crontab-sync/crontab.sh",
            "rust/reference/store-inputs.jsonl")


SOURCE_INPUTS = source_inputs(ROOT)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate_go_environment(observed, versions):
    # Go's cfg.EnvFile returns an empty filename for GOENV=off; `go env`
    # reports that effective filename, not the literal process setting.
    require(versions == [observed.get("GOVERSION")]
            and all(observed.get(key) == "linux" for key in ("GOOS", "GOHOSTOS"))
            and all(observed.get(key) == "amd64" for key in ("GOARCH", "GOHOSTARCH"))
            and observed.get("CGO_ENABLED") == "1" and observed.get("GOENV") == ""
            and observed.get("GOFLAGS") == "" and observed.get("GOEXPERIMENT") == ""
            and observed.get("GOTOOLCHAIN") == "local", "ordinary pinned native Go environment differs")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    sys.modules[name] = result
    spec.loader.exec_module(result)
    return result


def write_json(path, value):
    with path.open("x", encoding="utf-8") as stream:
        json.dump(value, stream, indent=2, ensure_ascii=False)
        stream.write("\n")


def regular(path):
    require(not path.is_symlink() and path.is_file(), f"not an ordinary owned file: {path}")
    return path


def inventory(directory, exclude_report=False):
    result = {}
    require(directory.is_dir() and not directory.is_symlink(), "source directory is absent or linked")
    for path in sorted(directory.rglob("*"), key=lambda item: item.relative_to(directory).as_posix().encode("utf-8")):
        require(not path.is_symlink(), f"source symlink is unsupported: {path}")
        if path.is_dir():
            continue
        regular(path)
        name = path.relative_to(directory).as_posix()
        if exclude_report and name == "replay-report.md":
            continue
        result[name] = digest(path)
    return result


def corpus_digest(directory):
    result = hashlib.sha256()
    for name in inventory(directory, exclude_report=True):
        relative = name.encode("utf-8")
        content = (directory / name).read_bytes()
        result.update(len(relative).to_bytes(8, "little"))
        result.update(relative)
        result.update(len(content).to_bytes(8, "little"))
        result.update(content)
    return result.hexdigest()


def frozen(root):
    directory = root / "rust/app-cases"
    require(corpus_digest(directory) == CORPUS_SHA, "frozen corpus bytes changed")
    require(digest(directory / "rust-anything.json") == CONFIG_SHA, "frozen case order changed")
    config = json.loads((directory / "rust-anything.json").read_bytes())
    names = config["recorded"]
    require(len(names) == CASES and len(set(names)) == CASES, "case inventory is incomplete or duplicated")
    arguments = {}
    for name in names:
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_-]+", name), "unsupported case name")
        value = tomllib.loads((directory / f"{name}.toml").read_text(encoding="utf-8"))
        require(isinstance(value.get("args"), list)
                and all(isinstance(item, str) for item in value["args"]), "case arguments are absent")
        arguments[name] = value["args"]
    source = root / "rust/reference/cli-known-diffs.json"
    local = root / "rust/app/replay/known-diffs.json"
    require(digest(source) == POLICY_SHA and source.read_bytes() == regular(local).read_bytes(),
            "approved policy differs from frozen source")
    policy = json.loads(source.read_bytes())
    require(isinstance(policy, list) and len(policy) == APPROVED, "approval inventory is incomplete")
    approvals = {}
    for item in policy:
        require(set(item) == {"case", "args", "problems", "reason"}
                and isinstance(item["reason"], str) and item["reason"], "approval lacks an exact reason/envelope")
        name = item["case"]
        require(name in arguments and name not in approvals and item["args"] == arguments[name],
                "approval is duplicated, stale or has wrong arguments")
        approvals[name] = {key: item[key] for key in ("case", "args", "problems")}
    return arguments, approvals


def binding(root):
    app = root / "rust/app"
    path = regular(app / "rust-anything-replay.json")
    value = json.loads(path.read_bytes())
    require(value.get("schema") == "rust-anything/application-replay@1"
            and value.get("driver") == "recorded_cli"
            and value.get("persistent_test") == "tests/app_cases.rs"
            and value.get("cases") == CASES and value.get("approved") == APPROVED
            and value.get("corpus_sha256") == CORPUS_SHA
            and value.get("approvals") == {"path": "replay/known-diffs.json", "sha256": POLICY_SHA}
            and value.get("original_aliases") == ["bin/cron-person-go-reference"],
            "typed replay contract changed")
    sources = value.get("sources")
    required = {"examples/recorded_cli.rs", "tests/app_cases.rs", "tests/fixture_protocol.rs",
                "tests/support/fixture.rs", "tests/support/replay.rs"}
    require(isinstance(sources, dict) and set(sources) == required, "typed source binding is incomplete")
    for name, expected in sources.items():
        require(digest(regular(app / name)) == expected, f"stale typed source binding: {name}")
    return {"sha256": digest(path), "sources": sources}


def validate_raw(value, arguments, approvals, native, fallback):
    """Validate genuine raw comparator envelopes, without rewriting failures."""
    require(isinstance(value, dict) and set(value) == {
        "build", "passed", "total", "skipped", "failures", "fallback", "report"}, "missing/unknown raw result fields")
    require(isinstance(value["build"], list) and value["build"]
            and all(isinstance(word, str) and word for word in value["build"])
            and isinstance(value["report"], str) and value["report"], "raw process provenance is missing")
    expected = CASES - APPROVED if native else CASES
    require(all(type(value[key]) is int for key in ("total", "passed", "skipped"))
            and value["total"] == CASES and value["passed"] == expected
            and value["skipped"] == 0, "partial/skipped/misclassified raw replay")
    failures = value["failures"]
    require(isinstance(failures, list) and len(failures) == (APPROVED if native else 0),
            "raw failures are missing or extra")
    remaining = dict(approvals) if native else {}
    accepted = []
    for failure in failures:
        require(isinstance(failure, dict) and set(failure) == {"case", "args", "problems"},
                "failure is not a full envelope")
        name = failure["case"]
        require(isinstance(name, str) and name in arguments and failure["args"] == arguments[name],
                "failure has unknown case or changed argv")
        require(name in remaining and failure == remaining.pop(name), "unexpected or duplicated approved envelope")
        accepted.append(name)
    require(not remaining, "stale approvals were not observed")
    observed = value["fallback"]
    if fallback == "zero":
        require(isinstance(observed, dict) and set(observed) == {"cases", "total", "rate", "names"}
                and type(observed["cases"]) is int and observed["cases"] == 0
                and type(observed["total"]) is int and observed["total"] == CASES
                and type(observed["rate"]) in (int, float) and observed["rate"] == 0
                and observed["names"] == [], "missing/nonzero fallback observation")
    else:
        require(fallback == "absent" and observed is None, "unexpected runtime fallback surface")
    return accepted


def raw_core(value):
    return {name: value[name] for name in ("total", "passed", "skipped", "failures", "fallback")}


def validate_acceptance(value, raw, accepted):
    require(value == {"schema": "rust-anything/replay-acceptance@1", "corpus_sha256": CORPUS_SHA,
                      "approvals_sha256": POLICY_SHA, "total": CASES,
                      "raw_passed": raw["passed"], "accepted": accepted},
            "tool acceptance receipt is stale or misclassifies raw failures")


def validate_checks(checklist, prefixes):
    require(isinstance(checklist, list) and checklist
            and all(isinstance(row, dict) and row.get("mark") in {"pass", "warn", "skip"} for row in checklist),
            "lift checklist contains failed or unknown checks")
    for prefix in prefixes:
        for check in ("fmt", "clippy", "cargo test", "unsafe"):
            selected = [row for row in checklist if row.get("name") == f"{prefix}: {check}"]
            require(len(selected) == 1 and selected[0]["mark"] == "pass", "whole Rust closure check is missing, duplicated or skipped")


def test_summary(data, persistent=False):
    text = data.decode("utf-8")
    rows = re.findall(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out", text)
    require(len(rows) == 1 and int(rows[0][0]) >= (12 if persistent else 2)
            and rows[0][1:] == ("0", "0", "0", "0"), "native test suite is absent, filtered or skipped")
    if persistent:
        require(text.count(PERSISTENT_MARKER) == 1, "persistent full-corpus acceptance is absent or repeated")


def validate_hard_kill(value, stdout, stderr):
    require(stdout == HARD_OUT and stderr == HARD_ERR, "hard-KILL lost or changed actual binary spool prefixes")
    require(value.get("tool_exit") == 1 and value.get("driver_result_present") is False
            and value.get("fixture_retained") is True and value.get("group_gone") is True
            and value.get("adopted_reaped") is True and value.get("target_signal") == signal.SIGKILL
            and value.get("controller_killed_survivor") is False and value.get("alive_after_12") is True,
            "hard-KILL probe passed, lost evidence, skipped TERM grace or left an owned survivor")
    supervisor = value.get("supervisor", {})
    require(supervisor.get("schema") == "rust-anything/fixture-supervisor@1"
            and type(supervisor.get("grace_ns")) is int and supervisor["grace_ns"] == KILL_GRACE_NS
            and type(supervisor.get("term_to_kill_ns")) is int and supervisor["term_to_kill_ns"] >= KILL_GRACE_NS
            and supervisor.get("term_sent") is True and supervisor.get("kill_sent") is True,
            "hard-KILL supervisor did not prove the full TERM-to-KILL grace")
    term = value.get("term_receipt", {})
    require(type(value.get("pid")) is int and term.get("schema") == "actual-application-lift/hostile-term@1"
            and type(term.get("pid")) is int and term["pid"] == value["pid"]
            and type(term.get("signal")) is int and term["signal"] == signal.SIGTERM,
            "hostile target did not record actual TERM delivery")


def export_source_inputs(project, destination, before):
    """Preserve the current frontend and fixture compile inputs outside Cargo crates."""
    require(all(name in before for name in SOURCE_INPUTS), "compile input missing from original tracked inventory")
    result = {}
    for name in SOURCE_INPUTS:
        source = project / name
        require(not any((project / Path(*Path(name).parts[:count])).is_symlink()
                        for count in range(1, len(Path(name).parts) + 1)), "linked compile input")
        after = digest(regular(source))
        require(after == before[name], f"compile input changed during lift: {name}")
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with source.open("rb") as incoming, target.open("xb") as outgoing:
            shutil.copyfileobj(incoming, outgoing)
        exported = digest(regular(target))
        require(exported == after, f"exported compile input differs: {name}")
        result[name] = {"before_sha256": before[name], "after_sha256": after, "export_sha256": exported}
    return result


class Cancelled(BaseException):
    def __init__(self, number):
        super().__init__(f"qualification interrupted by signal {number}")
        self.number = number


class HostileReaper:
    """Reap only the hostile target adopted by this probe's subreaper."""

    def __init__(self, directory):
        self.directory = directory
        self.process = None
        self.reaped = None

    def poll(self, tool_pid):
        if self.reaped is not None:
            return
        candidates = list(self.directory.glob(f"rust-anything-app-run-{tool_pid}-*"))
        require(len(candidates) <= 1, "hostile probe created multiple owned sandboxes")
        if not candidates:
            return
        source = candidates[0] / "capture/hostile-process.json"
        if not source.exists():
            return
        try:
            process = json.loads(regular(source).read_bytes())
        except json.JSONDecodeError:
            return  # The target may still be writing its startup receipt.
        pid, group = process["pid"], process["pgid"]
        require(type(pid) is int and type(group) is int and pid > 1 and group > 1
                and pid != group and group not in (os.getpgrp(), tool_pid)
                and pid not in (os.getpid(), tool_pid), "invalid hostile process ownership")
        require(self.process is None or self.process == process, "hostile process receipt changed")
        self.process = process
        try:
            reaped, status = os.waitpid(pid, os.WNOHANG)
        except ChildProcessError:
            return  # Still owned by the fixture driver; adoption has not happened.
        if reaped:
            require(reaped == pid, "reaped a foreign hostile target")
            self.reaped = reaped, status


class Run:
    """Linux leader remains unreaped until its inherited group has been killed."""

    def __init__(self, evidence, cwd, environment):
        self.evidence, self.cwd, self.environment = evidence, cwd, environment
        self.requested = 0
        self.rows = []
        self.handlers = {}

    def install(self):
        for number in (signal.SIGTERM, signal.SIGINT):
            self.handlers[number] = signal.signal(number, lambda received, _frame: setattr(self, "requested", received))

    def restore(self):
        for number, handler in self.handlers.items():
            signal.signal(number, handler)

    def command(self, name, argv, timeout=300, codes=(0,), cwd=None, poll=None):
        require(re.fullmatch(r"[a-z0-9-]+", name) is not None, "invalid command evidence name")
        stdout = self.evidence / f"{name}.stdout.log"
        stderr = self.evidence / f"{name}.stderr.log"
        row = {"name": name, "argv": [str(word) for word in argv], "cwd": str(cwd or self.cwd),
               "deadline_seconds": timeout, "cleanup": "KILL inherited group before reaping leader"}
        if Path(row["argv"][0]).name == "rust-anything":
            row["prior_tool_scratch"] = sorted(str(path) for prefix in ("rust-anything-lift-", "rust-anything-app-run-")
                                               for path in Path(tempfile.gettempdir()).glob(prefix + "*"))
        started = time.monotonic()
        child = None
        error = None
        try:
            if self.requested:
                raise Cancelled(self.requested)
            with stdout.open("xb") as out, stderr.open("xb") as err:
                child = subprocess.Popen(row["argv"], cwd=cwd or self.cwd, env=self.environment,
                    stdin=subprocess.DEVNULL, stdout=out, stderr=err, start_new_session=True)
                row["pid"] = child.pid
                timed_out = False
                while True:
                    if poll is not None:
                        poll(child.pid)
                    if self.requested or time.monotonic() - started >= timeout:
                        timed_out = not self.requested
                        break
                    exited = os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
                    if exited is not None:
                        break
                    time.sleep(.05)
                if self.requested or timed_out:
                    self._signal(child.pid, signal.SIGTERM)
                    end = time.monotonic() + 12
                    while time.monotonic() < end:
                        time.sleep(min(.05, max(0, end - time.monotonic())))
                self._signal(child.pid, signal.SIGKILL)
                row["group_kill_before_reap"] = True
                if "prior_tool_scratch" in row:
                    row["retained_tool_scratch"] = [str(path) for prefix in ("rust-anything-lift-", "rust-anything-app-run-")
                        for path in Path(tempfile.gettempdir()).glob(f"{prefix}{child.pid}-*")
                        if str(path) not in row["prior_tool_scratch"]]
                row["exit"] = child.wait(timeout=5)
                row["timed_out"] = timed_out
                row["signal"] = self.requested
                if self.requested:
                    raise Cancelled(self.requested)
                if timed_out:
                    raise TimeoutError(f"{name} exceeded {timeout}s; raw streams retained")
                require(row["exit"] in codes, f"{name} exited {row['exit']}; raw streams retained")
        except BaseException as failure:
            error = failure
            row["error"] = f"{type(failure).__name__}: {failure}"
            if child is not None and "exit" not in row:
                self._signal(child.pid, signal.SIGKILL)
                row["group_kill_before_reap"] = True
                try:
                    row["exit"] = child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    row["shutdown_unverified"] = True
                    failure.add_note("owned leader did not reap after group KILL; staging retained")
        finally:
            row["seconds"] = round(time.monotonic() - started, 3)
            for key, path in (("stdout", stdout), ("stderr", stderr)):
                if path.exists():
                    row[key] = {"path": str(path), "bytes": path.stat().st_size, "sha256": digest(path)}
            self.rows.append(row)
            with (self.evidence / "commands.jsonl").open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(row) + "\n")
        if error is not None:
            raise error
        return stdout.read_bytes()

    @staticmethod
    def _signal(pid, number):
        try:
            os.killpg(pid, number)
        except ProcessLookupError:
            pass


def environment():
    result = dict(os.environ)
    for key in list(result):
        if (key.startswith(("RUST_ANYTHING_", "CRON_PERSON_"))
                or (key.startswith("CARGO_TARGET_") and key != "CARGO_TARGET_DIR")
                or key in {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC", "RUSTC_WRAPPER",
                           "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "GOOS", "GOARCH", "GOROOT",
                           "GOTMPDIR", "TMPDIR", "TMP", "TEMP", "HISTORY_TIMEZONE_GO_REFERENCE",
                           "CRON_REFERENCE_TRANSPORT", "CRON_FIXTURE"}):
            result.pop(key)
    result.update(GOPROXY="off", GOTOOLCHAIN="local", GOENV="off", GOFLAGS="", GOEXPERIMENT="",
                  CGO_ENABLED="1", CARGO_NET_OFFLINE="true", RUSTUP_TOOLCHAIN=TOOLCHAIN,
                  PYTHONUTF8="1", PYTHONIOENCODING="utf-8", AGENT="1")
    return result


def cargo_artifact(output, manifest, target, kind):
    found = set()
    for line in output.splitlines():
        if not line.startswith(b"{"):
            continue
        row = json.loads(line)
        if (row.get("reason") == "compiler-artifact" and row.get("target", {}).get("name") == target
                and kind in row["target"]["kind"] and row.get("executable")):
            require(Path(row["manifest_path"]).resolve() == manifest.resolve(), "foreign Cargo executable manifest")
            found.add(str(Path(row["executable"]).resolve()))
    require(len(found) == 1, "Cargo did not attribute exactly one actual executable")
    return regular(Path(found.pop()))


def closure(project):
    """Include dev/build and every target-specific first-party path dependency."""
    pending = [project / "rust/app"]
    seen = set()
    while pending:
        directory = pending.pop().resolve()
        require(directory.is_relative_to(project / "rust") and not directory.is_symlink(), "foreign Rust path dependency")
        if directory in seen:
            continue
        seen.add(directory)
        manifest = tomllib.loads(regular(directory / "Cargo.toml").read_text(encoding="utf-8"))

        def visit(value):
            if not isinstance(value, dict):
                return
            for key, item in value.items():
                if key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    for dependency in item.values():
                        if isinstance(dependency, dict) and "path" in dependency:
                            pending.append(directory / dependency["path"])
                else:
                    visit(item)

        visit(manifest)
    return sorted(seen)


class Qualification:
    def __init__(self, evidence, work, tool):
        self.evidence, self.work, self.tool = evidence, work, tool.resolve()
        self.project = work / "project"
        self.env = environment()
        self.env["PATH"] = str(self.tool.parent) + os.pathsep + self.env.get("PATH", "")
        self.run = Run(evidence, self.project, self.env)
        self.immutable = {}
        self.receipts = []

    def native_object(self, path):
        release = load_module("actual_lift_release_identity", ROOT / "scripts/rust_release.py")
        require(release.object_target(release.read_binary(path)) == ("linux", "amd64"),
                f"actual executable is not native Linux amd64: {path}")
        return {"path": str(path), "sha256": digest(path)}

    def stage(self):
        require(not self.work.exists(), "working directory already exists; foreign ownership refused")
        self.work.mkdir(parents=True)
        self.project.mkdir()
        # Ask Git for the source selection; never copy ignored binaries/caches.
        selected = self.run.command("source-tracked-paths", ["git", "ls-files", "-z"], cwd=ROOT)
        self.tracked = [item.decode("utf-8") for item in selected.split(b"\0") if item]
        require(self.tracked and len(self.tracked) == len(set(self.tracked)), "Git source inventory is empty/duplicated")
        self.before = {}
        for name in self.tracked:
            relative = Path(name)
            require(not relative.is_absolute() and ".." not in relative.parts, "foreign tracked path")
            source = regular(ROOT / relative)
            require(not any(parent.is_symlink() for parent in source.parents if parent != ROOT.parent),
                    "linked source parent is unsupported")
            destination = self.project / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, destination)
            self.before[name] = digest(source)
        write_json(self.evidence / "source-before.json", self.before)
        (self.project / ".tmp").mkdir()
        self.env["CRON_PERSON_TEST_REFERENCE_ROOT"] = str(self.project)
        self.arguments, self.approvals = frozen(self.project)
        self.contract = binding(self.project)
        self.check_prefixes = ["rust/app" if path.name == "app" else path.name for path in closure(self.project)]
        for name, value in self.before.items():
            if (name.startswith(("cmd/", "internal/", "rust/reference/", "rust/app-cases/"))
                    or name in {"go.mod", "go.sum", "rust/app/rust-anything-replay.json", "rust/app/replay/known-diffs.json"}
                    or name.startswith("rust/app/tests/") or name == "rust/app/examples/recorded_cli.rs"):
                if name != "rust/app-cases/replay-report.md":
                    self.immutable[name] = value

    def identity(self):
        require(platform.system() == "Linux" and platform.machine().lower() in {"x86_64", "amd64"}
                and os.environ.get("RUNNER_ARCH") == "X64" and hasattr(os, "WNOWAIT"),
                "actual lift controller requires the native Linux amd64 hosted runner")
        compiler = Path(self.run.command("pinned-rustc-path", ["rustup", "which", "--toolchain", TOOLCHAIN, "rustc"])
                        .decode().strip()).resolve(strict=True)
        identity = self.run.command("pinned-rustc-identity", [compiler, "-vV"])
        require(b"release: 1.100.0\n" in identity and b"host: x86_64-unknown-linux-gnu\n" in identity,
                "pinned Rust compiler identity differs")
        require(self.run.command("path-rustc-identity", ["rustc", "-vV"]) == identity, "PATH compiler is not pinned")
        self.env["RUSTC"] = str(compiler)
        require(self.run.command("bun-version", ["bun", "--version"]).strip() == b"1.4.5", "Bun fixture runtime is not pinned")
        expected_go = re.findall(r"(?m)^toolchain\s+(\S+)\s*$", (self.project / "go.mod").read_text())
        go = json.loads(self.run.command("go-native-environment", ["go", "env", "-json", "GOVERSION", "GOOS", "GOARCH",
            "GOHOSTOS", "GOHOSTARCH", "CGO_ENABLED", "GOENV", "GOFLAGS", "GOEXPERIMENT", "GOTOOLCHAIN"]))
        validate_go_environment(go, expected_go)
        artifact = self.tool.parent
        self.tool_identity = self.native_object(regular(self.tool))
        require((artifact / "upstream-revision.txt").read_text().strip() == UPSTREAM, "foreign tool upstream")
        require((artifact / "SHA256SUMS").read_text().strip() == f"{digest(self.tool)}  rust-anything", "tool executable hash changed")
        require(self.run.command("tool-version", [self.tool, "--version"]) == (artifact / "version.txt").read_bytes(),
                "tool version receipt differs")
        manifest = json.loads((ROOT / "rust/tooling/application-lift-manifest.json").read_bytes())
        require(manifest["upstreamCommit"] == UPSTREAM and len(manifest["patchesInOrder"]) == 3,
                "tool composition manifest differs")
        for index, entry in enumerate(manifest["patchesInOrder"]):
            source = ROOT / entry["path"]
            supplied = artifact / ("applied.patch" if index == 0 else source.name)
            require(digest(source) == entry["sha256"] and source.read_bytes() == regular(supplied).read_bytes(),
                    "tool artifact does not contain the reviewed patch composition")
        for name in ("application-lift-manifest.json", "managed-reference-manifest.json"):
            require((artifact / name).read_bytes() == (ROOT / "rust/tooling" / name).read_bytes(), "tool manifest differs from source")
        write_json(self.evidence / "native-tool-identity.json", {"tool": self.tool_identity, "go": go,
            "rustc": {"path": str(compiler), "identity": identity.decode()}, "composition": manifest["patchesInOrder"]})

    def receipt(self, name, raw, source_bytes, accepted):
        value = {"schema": "cron-person/actual-lift-acceptance@1", "raw_sha256": sha(source_bytes),
            "corpus_sha256": CORPUS_SHA, "policy_sha256": POLICY_SHA, "contract": self.contract,
            "tool": self.tool_identity, "raw_passed": raw["passed"], "total": raw["total"],
            "accepted_envelopes": [self.approvals[case] for case in accepted], "fallback": raw["fallback"]}
        write_json(self.evidence / f"{name}.acceptance.json", value)
        self.receipts.append(name)

    def replay(self, name, repo, command, native, fallback):
        output = self.run.command(name, [self.tool, "app", "replay", repo, "--build", command, "--json"],
                                  timeout=1800, codes=(1,) if native else (0,))
        raw = json.loads(output)
        accepted = validate_raw(raw, self.arguments, self.approvals, native, fallback)
        self.receipt(name, raw, output, accepted)
        return raw

    def check_immutable(self):
        require(all(digest(regular(ROOT / name)) == value for name, value in self.before.items()), "original checkout changed")
        require(all(digest(regular(self.project / name)) == value for name, value in self.immutable.items()),
                "lift changed original Go/fixture/corpus/policy bytes")
        frozen(self.project)
        require(binding(self.project) == self.contract, "typed source/policy binding changed during lift")

    def refresh_originals(self, units):
        """Refresh host-bound provenance through two actual, unchanged original recordings."""
        recordings = load_module("actual_lift_original_recordings", ROOT / "rust/reference/linux-qualification.py")
        for unit in units:
            require(unit in {"crontab", "display", "dashboard"}, "unsupported original refresh")
            crate = self.project / f"rust/{unit}-rs"
            retained = self.evidence / ("fresh-originals-" + unit)
            retained.mkdir()
            frozen_bytes = regular(crate / "cases.jsonl").read_bytes()
            (retained / "frozen-cases.jsonl").write_bytes(frozen_bytes)
            shutil.copy2(regular(crate / "recorded-from.json"), retained / "recorded-from-before.json")
            inputs = retained / "original-inputs.jsonl"
            inputs.write_bytes(recordings.recording_inputs(frozen_bytes))
            captures = []
            for number in (1, 2):
                try:
                    self.run.command(f"record-{unit}-{number}",
                        [self.tool, "record", crate, "--count", "0", "--inputs", inputs], timeout=1200)
                finally:
                    # A failed recorder's partial bytes remain evidence, never acceptance.
                    for name in ("cases.jsonl", "recorded-from.json"):
                        source = crate / name
                        if source.is_file():
                            shutil.copy2(source, retained / f"original-{number}-{name}")
                captures.append(regular(crate / "cases.jsonl").read_bytes())
            write_json(retained / "verified.json", recordings.verify_fresh_recordings(frozen_bytes, *captures))

    def hard_kill_probe(self):
        # The deliberately killed driver cannot reap its target. Adopt only for
        # this probe, and reap only the PID written by our actual hostile target.
        libc = ctypes.CDLL(None, use_errno=True)
        prior = ctypes.c_int()
        require(libc.prctl(37, ctypes.byref(prior), 0, 0, 0) == 0, "cannot read Linux subreaper state")
        require(libc.prctl(36, 1, 0, 0, 0) == 0, "cannot establish hostile-probe subreaper")
        state = {"complete": False, "prior_subreaper": prior.value, "controller_killed_survivor": False}
        try:
            executable = self.work / "hostile-target.py"
            require("\n" not in sys.executable and " " not in sys.executable, "unsupported Python shebang")
            text = f"#!{sys.executable}\n" + (
                "import json,os,signal,time\n"
                "from pathlib import Path\n"
                "capture=Path(os.environ['CRON_PERSON_REPLAY_CAPTURE_DIRECTORY'])\n"
                "term_recorded=False\n"
                "def term(received,frame):\n"
                " global term_recorded\n"
                " if term_recorded: return\n"
                " term_recorded=True\n"
                " with (capture/'hostile-term.json').open('x') as stream:\n"
                "  json.dump({'schema':'actual-application-lift/hostile-term@1','pid':os.getpid(),'signal':received},stream)\n"
                "signal.signal(signal.SIGTERM,term)\n"
                "started=time.monotonic()\n"
                "with (capture/'hostile-process.json').open('x') as stream:\n"
                " json.dump({'pid':os.getpid(),'pgid':os.getpgrp(),'started':started},stream)\n"
                f"os.write(1,{HARD_OUT!r})\nos.write(2,{HARD_ERR!r})\n"
                "time.sleep(12)\n"
                "with (capture/'hostile-alive-after-12.json').open('x') as stream:\n"
                " json.dump({'pid':os.getpid(),'seconds':time.monotonic()-started},stream)\n"
                "while True: time.sleep(1)\n")
            with executable.open("x", encoding="utf-8") as stream:
                stream.write(text)
            executable.chmod(0o700)
            state["target"] = {"path": str(executable), "sha256": digest(executable)}
            name = "hostile-hard-kill-spool"
            case = next(iter(self.arguments))
            command_error = None
            output = b""
            reaper = HostileReaper(Path(tempfile.gettempdir()))
            try:
                output = self.run.command(name, [self.tool, "app", "replay", self.project, "--build", shlex.quote(str(executable)),
                    "--case", case, "--timeout", "1", "--json"], timeout=900, codes=(1,), poll=reaper.poll)
            except BaseException as failure:
                command_error = failure
                state["command_error"] = f"{type(failure).__name__}: {failure}"
            row = self.run.rows[-1]
            state["tool_exit"] = row["exit"]
            candidates = [Path(path) for path in row.get("retained_tool_scratch", [])
                          if Path(path).name.startswith(f"rust-anything-app-run-{row['pid']}-")]
            require(len(candidates) == 1, "hard-KILL did not retain one exact owned sandbox")
            sandbox = candidates[0]
            capture = sandbox / "capture"
            state["sandbox"] = str(sandbox)
            process = json.loads(regular(capture / "hostile-process.json").read_bytes())
            pid, group = process["pid"], process["pgid"]
            require(type(pid) is int and type(group) is int and pid > 1 and group > 1
                    and pid != group and group != os.getpgrp() and group != row["pid"], "invalid hostile process ownership")
            state.update(process)
            state["target_seconds"] = time.monotonic() - process["started"]
            # waitpid(known PID) proves adoption; no broad wait(-1) steals ownership.
            require(reaper.process is None or reaper.process == process, "hostile target differs from adopted receipt")
            reaped, status = reaper.reaped if reaper.reaped is not None else os.waitpid(pid, os.WNOHANG)
            if reaped == 0:
                state["controller_killed_survivor"] = True
                os.kill(pid, signal.SIGKILL)  # This still-waitable direct child reserves its PID.
                deadline = time.monotonic() + 5
                while reaped == 0 and time.monotonic() < deadline:
                    time.sleep(.01)
                    reaped, status = os.waitpid(pid, os.WNOHANG)
            state["adopted_reaped"] = reaped == pid
            state["target_signal"] = os.WTERMSIG(status) if os.WIFSIGNALED(status) else None
            try:
                os.killpg(group, 0)  # Read-only verification; never signal this released identity.
                state["group_gone"] = False
            except ProcessLookupError:
                state["group_gone"] = True
            state["fixture_retained"] = (sandbox / "cwd/fixture").is_dir()
            state["driver_result_present"] = (capture / "driver-result.json").exists()
            alive = json.loads(regular(capture / "hostile-alive-after-12.json").read_bytes())
            state["alive_after_12"] = alive.get("pid") == pid and alive.get("seconds", 0) >= 12
            out, err = regular(capture / "raw.stdout").read_bytes(), regular(capture / "raw.stderr").read_bytes()
            state["raw_sha256"] = {"stdout": sha(out), "stderr": sha(err)}
            for key, filename in (("supervisor", "supervisor.json"), ("term_receipt", "hostile-term.json")):
                data = regular(capture / filename).read_bytes()
                state[f"{key}_sha256"] = sha(data)
                state[key] = json.loads(data)
            if command_error is not None:
                raise command_error
            if output.strip():
                raw = json.loads(output)
                require(raw.get("total") == 1 and raw.get("passed") == 0 and raw.get("skipped") == 0
                        and len(raw.get("failures", [])) == 1 and raw["failures"][0].get("case") == case,
                        "hostile target was accepted or wrong frozen case ran")
            validate_hard_kill(state, out, err)
            self.check_immutable()
            state["complete"] = True
        except BaseException as failure:
            state["error"] = f"{type(failure).__name__}: {failure}"
            raise
        finally:
            restored = libc.prctl(36, prior.value, 0, 0, 0) == 0
            state["subreaper_restored"] = restored
            write_json(self.evidence / "hard-kill-spool-probe.json", state)
            require(restored, "cannot restore prior Linux subreaper state")

    def lifted_source(self):
        destination = self.evidence / "lifted-source"
        destination.mkdir()
        for directory in closure(self.project) + [self.project / "rust/app-cases"]:
            target = destination / directory.relative_to(self.project)
            shutil.copytree(directory, target, ignore=shutil.ignore_patterns("target", ".git", ".rust-anything"))
        shutil.copy2(self.project / "rust/DECISIONS.md", destination / "rust/DECISIONS.md")
        inputs = export_source_inputs(self.project, destination, self.before)
        files = inventory(destination)
        write_json(destination / "qualified-source-files.json", files)
        write_json(destination / "qualified-source-inputs.json", inputs)
        return {"files": len(files), "manifest_sha256": digest(destination / "qualified-source-files.json"),
                "sourceInputs": inputs, "sourceInputs_sha256": digest(destination / "qualified-source-inputs.json")}

    def retain_tool_scratch(self):
        """Retain new exact-PID tool stages/sandboxes, without following links."""
        retained = []
        for row in self.run.rows:
            if "prior_tool_scratch" not in row or "pid" not in row:
                continue
            for name in row.get("retained_tool_scratch", []):
                source = Path(name)
                if not source.is_dir() or source.is_symlink():
                    continue
                destination = self.evidence / "tool-retained" / row["name"] / source.name
                links = {}

                def copy(directory, target):
                    target.mkdir(parents=True)
                    for item in directory.iterdir():
                        if item.name in {"target", ".git"}:
                            continue
                        output = target / item.name
                        if item.is_symlink():
                            links[str(item.relative_to(source))] = os.readlink(item)
                        elif item.is_dir():
                            copy(item, output)
                        elif item.is_file():
                            shutil.copy2(item, output)

                copy(source, destination)
                write_json(destination / "retained-link-targets.json", links)
                retained.append({"source": str(source), "artifact": str(destination),
                                 "scope": "exact child PID observed before reap, absent before command; target caches omitted; links recorded without dereference"})
        write_json(self.evidence / "retained-tool-scratch.json", retained)

    def qualify(self):
        self.stage()
        self.identity()
        history = load_module("actual_lift_history_inputs", ROOT / "rust/reference/history-build.py")
        write_json(self.evidence / "history-source-identity.json", history.capture(self.run.command, self.env))
        write_json(self.evidence / "history-oracle.json", history.oracle(self.run.command, self.env, self.work / "history"))
        original = self.project / "bin/cron-person-go-reference"
        original.parent.mkdir(exist_ok=True)
        go_scratch = self.work / "go-build"
        go_scratch.mkdir()
        self.env["GOTMPDIR"] = str(go_scratch)
        try:
            self.run.command("build-fresh-ordinary-go", ["go", "build", "-a", "-mod=readonly", "-o", original, "./cmd/cron-person"], timeout=1200)
        finally:
            self.env.pop("GOTMPDIR", None)
        info = self.run.command("ordinary-go-linked-build-info", ["go", "version", "-m", original])
        require(b"CGO_ENABLED=1" in info and b"GOOS=linux" in info and b"GOARCH=amd64" in info, "Go binary lacks ordinary native CGO build identity")
        original_identity = self.native_object(original)
        write_json(self.evidence / "ordinary-go-provenance.json", original_identity | {"fresh": True, "cgo": True})
        self.env["CRON_PERSON_TEST_GO_REFERENCE"] = str(original)
        self.env["CRON_PERSON_GO_REFERENCE"] = str(self.work / "absent-original")
        require(not Path(self.env["CRON_PERSON_GO_REFERENCE"]).exists(), "runtime Go absence guard exists")
        manifest = self.project / "rust/app/Cargo.toml"
        built = self.run.command("build-native-front-door", ["cargo", "build", "--locked", "--offline", "--manifest-path", manifest,
            "--bin", "cron-person", "--message-format=json"], timeout=1200)
        native = cargo_artifact(built, manifest, "cron-person", "bin")
        native_identity = self.native_object(native)
        write_json(self.evidence / "native-front-door.json", native_identity)
        fixture = self.run.command("characterize-native-fixture", ["cargo", "test", "--locked", "--offline", "--manifest-path", manifest,
            "--test", "fixture_protocol", "--", "--nocapture", "--test-threads=1"], timeout=900)
        test_summary(fixture)
        self.hard_kill_probe()
        # A separate contract-free copy permits Bun's multiword command. Neither
        # native fixture nor policy is its own oracle: both execute fresh Go too.
        baseline = self.work / "bun-baseline"
        shutil.copytree(self.project / "rust/app-cases", baseline / "rust/app-cases")
        bun_go = shlex.join(["bun", str(self.project / "rust/reference/cli-run.mjs"), str(original)])
        bun_native = shlex.join(["bun", str(self.project / "rust/reference/cli-rust-run.mjs"), str(native)])
        go_bun = self.replay("go-bun-556", baseline, bun_go, False, "absent")
        go_typed = self.replay("go-native-fixture-556", self.project, shlex.quote(str(original)), False, "absent")
        require(raw_core(go_bun) == raw_core(go_typed), "native fixture does not reproduce independent Bun Go observations")
        rust_bun = self.replay("rust-bun-556", baseline, bun_native, True, "zero")
        rust_typed = self.replay("rust-native-fixture-556", self.project, shlex.quote(str(native)), True, "zero")
        require(raw_core(rust_bun) == raw_core(rust_typed), "native Rust fixture differs from Bun behavior")
        require(digest(original) == original_identity["sha256"] and digest(native) == native_identity["sha256"],
                "characterized original/native executable changed")
        self.check_immutable()
        self.refresh_originals(("crontab", "display", "dashboard"))
        self.check_immutable()
        output = self.run.command("actual-app-lift", [self.tool, "app", "lift", self.project, "--json"], timeout=3600)
        value = json.loads(output)
        expected_units = [row["crate"] for row in json.loads((ROOT / "rust/app/rust-anything.json").read_bytes())["units"]]
        require(value.get("lifted") is True and value.get("blockers") == [] and value.get("stage") is None
                and value.get("units") == expected_units and isinstance(value.get("removed"), list) and value["removed"],
                "actual app was not completely lifted")
        validate_checks(value.get("checklist"), self.check_prefixes)
        for name in value["removed"]:
            require(isinstance(name, str) and name.startswith("rust/") and ".." not in Path(name).parts
                    and not (self.project / name).exists(), "lift removal receipt names a foreign or remaining path")
        for key, receipt, fallback in (("replay_before", "acceptance_before", "zero"), ("replay", "acceptance_after", "absent")):
            raw = value.get(key)
            accepted = validate_raw(raw, self.arguments, self.approvals, True, fallback)
            validate_acceptance(value.get(receipt), raw, accepted)
            expected = raw_core(rust_typed) | {"fallback": raw["fallback"]}
            require(raw_core(raw) == expected, "lift changed the complete raw behavior envelopes")
            # Original stdout remains the authoritative raw result. This receipt
            # binds it and an explicitly extracted (never relabelled) subobject.
            extracted = json.dumps(raw, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()
            (self.evidence / f"lift-{key}.extracted.json").write_bytes(extracted)
            self.receipt(f"lift-{key}", raw, output, accepted)
            write_json(self.evidence / f"lift-{key}.binding.json", {"lift_stdout_sha256": sha(output),
                "extracted_raw_sha256": sha(extracted), "tool_receipt": value[receipt]})
        binary = regular(Path(value["binary"]))
        require(binary.resolve().is_relative_to(self.project / "rust/app/target"), "lift returned a foreign binary")
        lifted_binary = self.native_object(binary)
        persistent = self.run.command("persistent-cargo-556", ["cargo", "test", "--locked", "--offline", "--manifest-path", manifest,
            "--test", "app_cases", "--", "--nocapture", "--test-threads=1"], timeout=1800)
        test_summary(persistent, persistent=True)
        require(digest(binary) == lifted_binary["sha256"], "qualified lifted binary changed during persistent acceptance")
        require(digest(original) == original_identity["sha256"], "fresh Go oracle changed during the lift")
        self.check_immutable()
        source = self.lifted_source()
        write_json(self.evidence / "qualified.json", {"schema": "cron-person/actual-application-lift@1", "complete": True,
            "baseline": {"go_bun": CASES, "go_native_fixture": CASES}, "native": {"raw_passed": 538, "exact_approved": 18},
            "corpus_sha256": CORPUS_SHA, "policy_sha256": POLICY_SHA, "contract": self.contract,
            "tool": self.tool_identity, "binary": lifted_binary, "lifted_source": source,
            "receipts": self.receipts, "persistent_cargo_cases": CASES,
            "scope": "Linux amd64 actual project lift; other native hosts and generic tool qualification remain separate"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", required=True, type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--tool", required=True, type=Path)
    args = parser.parse_args()
    evidence, work = args.evidence.resolve(), args.work.resolve()
    require(evidence.is_relative_to(ROOT / ".state") and work.is_relative_to(ROOT / ".tmp"), "controller paths must be invocation-owned project state/scratch")
    require(not evidence.exists() and not work.exists(), "owned destination already exists")
    evidence.mkdir(parents=True)
    qualification = Qualification(evidence, work, args.tool)
    qualification.run.install()
    complete = False
    try:
        qualification.qualify()
        qualification.retain_tool_scratch()
        if qualification.run.requested:
            raise Cancelled(qualification.run.requested)
        complete = True
    except BaseException as failure:
        try:
            qualification.retain_tool_scratch()
        except BaseException as retention_error:
            failure.add_note(f"tool scratch retention failed: {retention_error}")
        write_json(evidence / "incomplete.json", {"complete": False, "error": f"{type(failure).__name__}: {failure}",
            "signal": qualification.run.requested, "retained_work": str(work), "notes": getattr(failure, "__notes__", [])})
        raise
    finally:
        # Failure evidence, raw fixtures and binaries stay in the exact owned
        # directory. The workflow uploads this directory even on cancellation.
        try:
            if complete:
                shutil.rmtree(work)
            write_json(evidence / "staging-cleanup.json", {"complete": complete, "work": str(work),
                "retained": work.exists(), "policy": "remove exact owned scratch only after complete acceptance and source retention"})
            if qualification.run.requested:
                raise Cancelled(qualification.run.requested)
        finally:
            qualification.run.restore()


if __name__ == "__main__":
    main()
