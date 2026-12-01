"""Manual Linux qualification; run from the repository with uv --no-project.

Builds no replacement expectations and never activates an installed migration tool.
LLVM's own file totals must agree with the reconstructed totals before test-only
source ranges are excluded. Missing or unmapped production files fail closed.
"""
import argparse
from contextlib import contextmanager
import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
TOOL_REVISION = "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b"
PATCH_SHA256 = "369f02623187f49d6fc5e5cb15415f79b43a1379e8d10c844111d012af1a60eb"
UNITS = ("display", "filelock", "hook", "crontab", "bootstrap", "cronrc",
         "config", "history", "store", "runner", "hook-export", "crontab-sync")
EXCLUDED = {
    "lib.rs": "generated FFI entry points", "wire.rs": "generated wire codec",
    "entry.rs": "module declarations and reexports; no implementation bodies",
}
PLATFORM_EXCLUDED = {"crontab": {"windows.rs"}, "bootstrap": {"windows.rs"},
                     "runner": {"windows_shell.rs"}}
BINARY_EXCLUDED = {"bootstrap": {"main.rs", "probe.rs"}}


def native_module():
    spec = importlib.util.spec_from_file_location("native_ci", ROOT / "rust/reference/native-ci.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@contextmanager
def coverage_exit_barrier(run, timeout=5):
    """Let successful interactive consumers finish their exit-time profile writes."""
    original = run.child
    children = []

    @contextmanager
    def graceful_child(*args, **kwargs):
        with original(*args, **kwargs) as child:
            children.append(child)
            yield child
            # A final JSON reply precedes process exit and LLVM's atexit write.
            # Closing input lets cooperative holders finish before Run.child's
            # existing unconditional TERM/KILL cleanup is allowed to run.
            if child.stdin is not None and not child.stdin.closed:
                child.stdin.close()
            try:
                code = child.wait(timeout=timeout)
            except subprocess.TimeoutExpired as error:
                raise RuntimeError("coverage consumer did not exit after EOF") from error
            if code:
                raise RuntimeError(f"coverage consumer exited with status {code}")

    run.child = graceful_child
    try:
        yield
    finally:
        run.child = original
        (run.state / "coverage-consumer-exits.json").write_text(json.dumps([
            {"pid": child.pid, "argv": child.args, "exit": child.returncode}
            for child in children
        ], indent=2) + "\n", encoding="utf-8")


def profile_manifest(directory):
    profiles = sorted(directory.glob("*.profraw"))
    records = []
    for path in profiles:
        data = path.read_bytes()
        records.append({"name": path.name, "bytes": len(data),
                        "sha256": hashlib.sha256(data).hexdigest(),
                        "header_hex": data[:16].hex()})
    return profiles, records


@contextmanager
def coverage_profile_directory(state, parent):
    with tempfile.TemporaryDirectory(prefix="linux-coverage-", dir=parent) as directory:
        scratch = Path(directory)
        try:
            yield scratch
        except BaseException as error:
            # Keep every raw profile on failure, including empty and corrupt
            # files. Header hashes alone cannot explain an interrupted write.
            try:
                profiles, records = profile_manifest(scratch)
                manifest = json.dumps(records, indent=2) + "\n"
                (state / "coverage-profiles.json").write_text(manifest, encoding="utf-8")
                with zipfile.ZipFile(state / "coverage-failed-profiles.zip", "w",
                                     compression=zipfile.ZIP_DEFLATED) as archive:
                    archive.writestr("coverage-profiles.json", manifest)
                    for path in profiles:
                        archive.write(path, path.name)
            except Exception as archive_error:
                error.add_note(f"could not retain failed coverage profiles: {archive_error}")
            raise


def source_scope(unit, root=ROOT):
    directory = root / f"rust/{unit}-rs/src"
    excluded = dict(EXCLUDED)
    excluded.update({name: "Windows-only; not compiled on Linux"
                     for name in PLATFORM_EXCLUDED.get(unit, set())})
    excluded.update({name: "binary entry point or fixture; outside library coverage"
                     for name in BINARY_EXCLUDED.get(unit, set())})
    sources = sorted(path.resolve() for path in directory.rglob("*.rs")
                     if str(path.relative_to(directory)) not in excluded)
    if not sources:
        raise ValueError(f"{unit}: no production source files")
    return sources, excluded


def rust_mask(source):
    """Keep Rust punctuation/line numbers while blanking strings and comments."""
    mask = list(source)
    index = 0
    while index < len(source):
        end = None
        if source.startswith("//", index):
            end = source.find("\n", index)
            if end < 0:
                end = len(source)
        elif source.startswith("/*", index):
            depth, end = 1, index + 2
            while depth and end < len(source):
                if source.startswith("/*", end):
                    depth, end = depth + 1, end + 2
                elif source.startswith("*/", end):
                    depth, end = depth - 1, end + 2
                else:
                    end += 1
            if depth:
                raise ValueError("unterminated Rust block comment")
        else:
            raw = re.match(r'(?:b|c)?r(#{0,255})"', source[index:])
            character = re.match(r"b?'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'", source[index:])
            if raw:
                close = '"' + raw[1]
                found = source.find(close, index + raw.end())
                if found < 0:
                    raise ValueError("unterminated Rust raw string")
                end = found + len(close)
            elif character:
                end = index + character.end()
            elif source[index] == '"':
                end = index + 1
                while end < len(source) and source[end] != '"':
                    end += 2 if source[end] == "\\" else 1
                if end >= len(source):
                    raise ValueError("unterminated Rust string")
                end += 1
        if end is None:
            index += 1
        else:
            mask[index:end] = ["\n" if char == "\n" else " " for char in source[index:end]]
            index = end
    return "".join(mask)


def test_lines(source):
    """Exclude complete, explicitly test-configured modules or test functions."""
    mask = rust_mask(source)
    pattern = (r"#\[cfg\((?:test|all\(test,\s*(?:unix|windows)\))\)\]\s*"
               r"(?:mod\s+\w+|#\[test\]\s*fn\s+\w+\s*\([^)]*\))\s*\{")
    excluded = set()
    for match in re.finditer(pattern, mask):
        depth, end = 1, match.end()
        while depth and end < len(mask):
            depth += (mask[end] == "{") - (mask[end] == "}")
            end += 1
        if depth:
            raise ValueError("unterminated test module")
        first = mask.count("\n", 0, match.start()) + 1
        last = mask.count("\n", 0, end) + 1
        excluded.update(range(first, last + 1))
    for match in re.finditer(r"#\[test\]", mask):
        if mask.count("\n", 0, match.start()) + 1 not in excluded:
            raise ValueError("unclassified inline test; update explicit test-module scope")
    return excluded


def function_report(text):
    """Read LLVM's per-instantiation line totals, without demangling or color."""
    result, path = {}, None
    for line in text.split("\n"):
        if line.startswith("File '") and line.endswith("':"):
            path = Path(line[6:-2]).resolve()
            continue
        if not line.strip() or line.startswith("Name") or set(line) == {"-"}:
            continue
        fields = line.split()
        if fields[0] == "TOTAL":
            continue
        if path is None or len(fields) != 7:
            raise ValueError(f"unexpected LLVM function report row: {line}")
        name, regions, missed_regions, region_percent, lines, missed_lines, percent = fields
        if not region_percent.endswith("%") or not percent.endswith("%"):
            raise ValueError(f"invalid LLVM percentages: {line}")
        count, missed = int(lines), int(missed_lines)
        if not 0 <= missed <= count or not 0 <= int(missed_regions) <= int(regions):
            raise ValueError(f"invalid LLVM function totals: {line}")
        key = path, name
        if key in result:
            raise ValueError(f"duplicate LLVM function: {key}")
        result[key] = {"count": count, "covered": count - missed}
    return result


def function_groups(functions, path, details):
    # LLVM sums definition groups and takes max totals across generic instantiations.
    # File segments instead count unique physical lines, changing closure denominators.
    groups = {}
    for function in functions:
        expanded = {region[6] for region in function["regions"] if region[7] == 1}
        primary = next((index for index in range(len(function["filenames"]))
                        if index not in expanded), None)
        if primary is None or Path(function["filenames"][primary]).resolve() != path:
            continue
        region = next((row for row in function["regions"] if row[5] == primary), None)
        if region is None:
            raise ValueError(f"function missing its primary region: {function['name']}")
        key = tuple(region[:2])
        detail = details.get((path, function["name"]))
        if detail is None:
            raise ValueError(f"missing LLVM function detail: {path}: {function['name']}")
        group = groups.setdefault(key, {"lines": {"count": 0, "covered": 0}, "covered": False})
        for name in ("count", "covered"):
            group["lines"][name] = max(group["lines"][name], detail[name])
        group["covered"] |= function["count"] > 0
    return groups


def metric(values):
    values = list(values)
    return {"count": len(values), "covered": sum(value > 0 for value in values)}


def group_totals(groups):
    return {"lines": {name: sum(group["lines"][name] for group in groups.values())
                      for name in ("count", "covered")},
            "functions": metric(group["covered"] for group in groups.values())}


def coverage_summary(report, details, sources, excluded, root=ROOT):
    files, functions = {}, []
    for data in report["data"]:
        functions.extend(data["functions"])
        for item in data["files"]:
            path = Path(item["filename"]).resolve()
            if path in files:
                raise ValueError(f"duplicate coverage file: {path}")
            files[path] = item
    missing = set(sources) - files.keys()
    if missing:
        raise ValueError(f"missing production mappings: {sorted(map(str, missing))}")
    result = {"files": {}, "excluded": excluded, "platform": "Linux x64",
              "threshold": 90, "scope": "compiled first-party library implementation and adapters"}
    for path in sources:
        item = files[path]
        groups = function_groups(functions, path, details)
        totals = group_totals(groups)
        for name in ("lines", "functions"):
            if totals[name] != {key: item["summary"][name][key] for key in ("count", "covered")}:
                raise ValueError(f"LLVM summary reconstruction differs: {path}: {name}")
        tests = test_lines(path.read_text(encoding="utf-8"))
        production = {loc: group for loc, group in groups.items() if loc[0] not in tests}
        totals = group_totals(production)
        if not totals["lines"]["count"] or not totals["functions"]["count"]:
            raise ValueError(f"no production mappings outside tests: {path}")
        result["files"][str(path.relative_to(root))] = {
            **totals,
            "excluded_test_lines": sorted(tests), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            "partly_uncovered_functions": [list(loc) for loc, group in production.items()
                                           if group["lines"]["covered"] < group["lines"]["count"]],
            "uncovered_functions": [list(loc) for loc, group in production.items() if not group["covered"]],
        }
    result["groups"] = {}
    for name, selected in (("first_party", list(result["files"].values())),
                           ("native", [value for path, value in result["files"].items()
                                       if not path.endswith("/port.rs")] )):
        if not selected:
            selected = list(result["files"].values())
        totals = {}
        for key in ("lines", "functions"):
            count = sum(item[key]["count"] for item in selected)
            covered = sum(item[key]["covered"] for item in selected)
            totals[key] = {"count": count, "covered": covered, "percent": covered * 100 / count}
        result["groups"][name] = totals
    return result


def enforce(summary):
    if any(item["covered"] * 100 < 90 * item["count"]
           for group in summary["groups"].values() for item in group.values()):
        raise ValueError("first-party or native coverage below 90%")


def artifacts(output, manifest):
    """Use Cargo's actual executable and shared-library paths, including cached builds."""
    found = {}
    for line in output.decode().split("\n"):
        if not line.startswith("{"):
            continue
        item = json.loads(line)
        if (item.get("reason") != "compiler-artifact"
                or Path(item["manifest_path"]).resolve() != manifest.resolve()):
            continue
        if item.get("executable"):
            found[item["target"]["name"]] = Path(item["executable"]).resolve()
        for name in item.get("filenames", []):
            if name.endswith(".so"):
                found["library-" + Path(name).name] = Path(name).resolve()
    return found


def recorded_gate_environment(unit, environment, go_environment):
    """Replay display's recorded HOME without relocating toolchains or caches."""
    result = dict(environment)
    if unit == "display":
        home = Path(environment["HOME"])
        result.setdefault("CARGO_HOME", str(home / ".cargo"))
        result.setdefault("RUSTUP_HOME", str(home / ".rustup"))
        for name in ("GOCACHE", "GOMODCACHE", "GOPATH"):
            if not go_environment.get(name):
                raise ValueError(f"missing actual Go cache location: {name}")
            result[name] = go_environment[name]
        result["HOME"] = "/home/alex"
    return result


def recording_inputs(recording):
    """Replay every frozen call in order, including duplicate calls and raw strings."""
    rows = [json.loads(line) for line in recording.decode().split("\n") if line.strip()]
    if not rows:
        raise ValueError("empty original recording")
    for row in rows:
        if (not isinstance(row, dict) or not isinstance(row.get("fn"), str)
                or not isinstance(row.get("args"), list)
                or ("ok" in row) == ("error" in row)):
            raise ValueError("invalid frozen original observation")
    return b"".join((json.dumps({"fn": row["fn"], "args": row["args"]},
                               ensure_ascii=True) + "\n").encode() for row in rows)


def verify_fresh_recordings(frozen, first, second):
    if first != frozen or second != frozen:
        raise ValueError("fresh original recordings differ from the frozen original bytes")
    return {"cases": len(recording_inputs(frozen).split(b"\n")) - 1,
            "sha256": hashlib.sha256(frozen).hexdigest(),
            "two_originals_byte_identical": True, "frozen_original_byte_identical": True}


class Qualification:
    def __init__(self, args):
        self.args = args
        self.module = native_module()
        self.run = self.module.Run(argparse.Namespace(
            evidence=args.evidence, target="x86_64-unknown-linux-gnu", goos="linux",
            goarch="amd64", runner_arch="X64"))

    def prepare(self):
        self.run.identity()
        self.run.prepare()
        if self.args.unit == "crontab-sync":
            with tempfile.TemporaryDirectory(prefix="linux-sync-fixture-", dir=ROOT / ".tmp") as directory:
                scratch = Path(directory)
                source = scratch / "probe.go"
                source.write_bytes((ROOT / "rust/reference/crontab-sync-probe.go.txt").read_bytes())
                self.run.command("prepare-sync-native", ["go", "build", "-o",
                    self.run.binary("sync-native"), source], env=dict(self.run.env, GOTMPDIR=str(scratch)))

    def gate(self):
        self.run.command("tool-version", [self.args.tool, "--version"])
        manifest = ROOT / f"rust/{self.args.unit}-rs/Cargo.toml"
        built = self.run.command("fixture-binaries", ["cargo", "build", "--manifest-path", manifest,
                                 "--locked", "--offline", "--bins", "--message-format=json"], timeout=900)
        paths = artifacts(built, manifest)
        if self.args.unit == "bootstrap":
            self.run.env["BOOTSTRAP_RUST_PROBE"] = str(paths["bootstrap-probe"])
        environment = self.run.env
        if self.args.unit == "display":
            actual = json.loads(self.run.command("gate-go-cache-locations",
                ["go", "env", "-json", "GOCACHE", "GOMODCACHE", "GOPATH"]))
            environment = recorded_gate_environment(self.args.unit, self.run.env, actual)
            receipt = {key: environment[key] for key in
                       ("HOME", "CARGO_HOME", "RUSTUP_HOME", "GOCACHE", "GOMODCACHE", "GOPATH")}
            (self.run.state / "recorded-gate-environment.json").write_text(
                json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
        try:
            self.run.command("gate", [self.args.tool, "gate", manifest.parent, "--json"],
                             env=environment, timeout=1500)
        except RuntimeError:
            # Preserve actual differing replies without replacing the gate's failure.
            try:
                self.run.command("gate-diff", [self.args.tool, "diff", manifest.parent, "--json"],
                                 env=environment, timeout=1500)
            except RuntimeError:
                pass
            raise

    def refresh(self):
        if self.args.unit != "crontab":
            raise ValueError("fresh recording qualification is scoped to crontab")
        crate = ROOT / "rust/crontab-rs"
        frozen = (crate / "cases.jsonl").read_bytes()
        inputs = self.run.state / "original-inputs.jsonl"
        inputs.write_bytes(recording_inputs(frozen))
        (self.run.state / "frozen-original.jsonl").write_bytes(frozen)
        shutil.copyfile(crate / "recorded-from.json", self.run.state / "recorded-from-before.json")
        captures = []
        for number in (1, 2):
            try:
                self.run.command(f"record-original-{number}", [self.args.tool, "record", crate,
                    "--count", "0", "--inputs", inputs], timeout=900)
            finally:
                # A failed recording may contain useful partial observations. Retain
                # those bytes without ever turning the failed command into success.
                for source in ("cases.jsonl", "recorded-from.json"):
                    path = crate / source
                    if path.is_file():
                        shutil.copyfile(path, self.run.state / f"original-{number}-{source}")
            captures.append((crate / "cases.jsonl").read_bytes())
        result = verify_fresh_recordings(frozen, *captures)
        (self.run.state / "fresh-originals.json").write_text(json.dumps(result, indent=2) + "\n")

    def proof(self):
        if self.args.unit != "crontab":
            raise ValueError("shadow qualification is scoped to crontab")
        crate = ROOT / "rust/crontab-rs"
        self.run.command("fresh-diff", [self.args.tool, "diff", crate, "--json"], timeout=900)
        generated = self.run.state / "crontabreference.generated.go"
        self.run.command("generate-shadow", [self.args.tool, "shadow", crate, "--out", generated])
        shadow = crate / "go/shadow/crontabreference.go"
        shutil.copyfile(shadow, self.run.state / "crontabreference.before.go")
        shutil.copyfile(generated, shadow)
        for mode in ("old", "shadow", "new"):
            self.run.command("replay-" + mode,
                ["go", "test", "-count=1", "-v", "./shadow"], cwd=crate / "go",
                env=dict(self.run.env, RUST_ANYTHING_MODE=mode), timeout=900)
        self.run.command("bridge-benchmark", [self.args.tool, "bench", crate, "--json"], timeout=900)

    def coverage(self):
        unit = self.args.unit
        manifest = ROOT / f"rust/{unit}-rs/Cargo.toml"
        sources, excluded = source_scope(unit)
        (ROOT / ".tmp").mkdir(exist_ok=True)
        with coverage_profile_directory(self.run.state, ROOT / ".tmp") as scratch:
            wrapper = ROOT / "rust/reference/linux-coverage-rustc.py"
            # Dependencies retain the ordinary warm cache. Workspace crates alone are instrumented.
            # One file per process needs no online merge pool. Intentional SIGKILL
            # probes must not interrupt the pool's file initialization or update.
            env = dict(self.run.env, RUSTC_WORKSPACE_WRAPPER=str(wrapper), CARGO_INCREMENTAL="0",
                       LLVM_PROFILE_FILE=str(scratch / "%p.profraw"))
            self.run.env = env
            built = self.run.command("coverage-binaries", ["cargo", "build", "--manifest-path", manifest,
                "--locked", "--offline", "--lib", "--bins", "--examples", "--message-format=json"], timeout=900)
            paths = artifacts(built, manifest)
            for selected, variable in native_module().PROBES.items():
                if unit == selected:
                    env[variable] = str(paths[selected + "-probe"])
            tested = self.run.command("coverage-tests", ["cargo", "test", "--manifest-path", manifest,
                "--locked", "--offline", "--lib", "--bins", "--tests", "--message-format=json"], timeout=900)
            paths.update({"test-" + key: value for key, value in artifacts(tested, manifest).items()})
            # Retain the existing real-process coverage consumers, including child profiles.
            for selected, script, key, variable in (
                ("runner", "runner-native.py", "runner-probe", "RUNNER_PROBE"),
                ("history", "history-native.py", "history-probe", "HISTORY_RUST_PROBE"),
            ):
                if unit == selected:
                    self.run.command("coverage-native-processes", [sys.executable, ROOT / "rust/reference" / script],
                                     env=dict(env, **{variable: str(paths[key])}), timeout=180)
            if unit == "crontab-sync":
                self.run.command("coverage-native-processes", [sys.executable,
                    ROOT / "rust/reference/crontab-sync-native.py", "--rust", paths["native_probe"],
                    "--go", self.run.binary("sync-native")], timeout=180)
            with coverage_exit_barrier(self.run):
                self.run.contracts(unit, "plain")
            sysroot = Path(self.run.command("sysroot", ["rustc", "--print", "sysroot"]).decode().strip())
            llvm = sysroot / "lib/rustlib/x86_64-unknown-linux-gnu/bin"
            profiles, records = profile_manifest(scratch)
            if not profiles:
                raise ValueError("no native coverage profiles")
            (self.run.state / "coverage-profiles.json").write_text(
                json.dumps(records, indent=2) + "\n", encoding="utf-8")
            profile = scratch / "merged.profdata"
            self.run.command("coverage-merge", [llvm / "llvm-profdata", "merge", "-sparse",
                                              *profiles, "-o", profile])
            binaries = sorted(set(paths.values()))
            if not binaries:
                raise ValueError("no actual Cargo executable artifacts")
            argv = [llvm / "llvm-cov", "export", "-instr-profile=" + str(profile), binaries[0]]
            for binary in binaries[1:]:
                argv += ["-object", binary]
            raw = self.run.command("coverage-export", [*argv, *sources])
            (self.run.state / "coverage.json.gz").write_bytes(gzip.compress(raw, mtime=0))
            self.run.state.joinpath("coverage-export.log").unlink()
            argv[1] = "report"
            details = self.run.command("coverage-functions", [*argv, "--show-functions",
                "--show-branch-summary=false", "--show-mcdc-summary=false", "--use-color=false", *sources])
            summary = coverage_summary(json.loads(raw), function_report(details.decode()), sources, excluded)
            summary["objects"] = list(map(str, binaries))
            summary["profile_files"] = len(profiles)
            summary["llvm"] = self.run.command("coverage-llvm-version", [llvm / "llvm-cov", "--version"]).decode().strip()
            (self.run.state / "coverage-summary.json").write_text(json.dumps(summary, indent=2) + "\n")
            enforce(summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--phase", choices=("prepare", "refresh", "gate", "proof", "coverage"), required=True)
    parser.add_argument("--unit", choices=UNITS, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--tool", type=Path)
    args = parser.parse_args()
    if not sys.platform.startswith("linux"):
        parser.error("Linux qualification requires a native Linux runner")
    if args.phase in ("refresh", "gate", "proof") and not args.tool:
        parser.error("recording, gate and shadow require the explicitly built patched tool")
    getattr(Qualification(args), args.phase)()


if __name__ == "__main__":
    main()
