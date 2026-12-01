"""Measure the assembled Linux application without replacing failed acceptance checks.

Invoke with uv run --no-project python. Setup alone fetches dependencies. The app
and shared Go timezone source form the measured production inventory; other
dependency libraries keep their separate coverage gates.
All LLVM mappings and raw child profiles are retained, including unsuccessful runs.
"""

import argparse
import gzip
import importlib.util
import json
import re
import shlex
import shutil
import signal
import tempfile
import zipfile
from pathlib import Path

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
    "libraries": "shared Go timezone source stays in this first-party denominator; other dependency libraries retain their separate unchanged gates",
    "other_acceptance": "six-host application behavior, exact custom TZif, managed SDK provenance, real cron and UI evidence remain separate; no waiver is added",
}
# Audited module reachability on native Linux. Do not infer omissions from a
# filename, a cfg string elsewhere in a file, or the absence of LLVM mappings.
LINUX_CFG_SOURCES = {
    "rust/go-timezone-rs/src/lib.rs": "8ca13c614a6da2a65db6de0cff0191f2b53379b1bddfc7deed59fb8a0185b815",
    "rust/go-timezone-rs/src/windows.rs": "ff7b92546f4e40e0cc65fc939b0419a9ed4d6d2b71e05af92eb5257c080bb5d4",
}
LINUX_PLATFORM_EXCLUSIONS = {
    "rust/go-timezone-rs/src/windows.rs": {
        "reason": "The shared timezone windows module is gated by #[cfg(windows)].",
        "cfg_sources": ("rust/go-timezone-rs/src/lib.rs",),
    },
    "rust/go-timezone-rs/src/windows_abbreviations.rs": {
        "reason": "The abbreviations module is reachable only through the #[cfg(windows)] windows module.",
        "cfg_sources": ("rust/go-timezone-rs/src/lib.rs", "rust/go-timezone-rs/src/windows.rs"),
    },
}
SOURCE_DIRECTORIES = ("rust/app/src", "rust/go-timezone-rs/src")


def source_inventory(root=ROOT, *, directories=SOURCE_DIRECTORIES,
                     exclusions=LINUX_PLATFORM_EXCLUSIONS, cfg_sources=LINUX_CFG_SOURCES):
    directories = [root / name for name in directories]
    for directory in directories:
        if directory.is_symlink() or any(path.is_symlink() for path in directory.rglob("*")):
            raise ValueError("application source escapes its inventory through a symlink")
        if not directory.is_dir():
            raise ValueError(f"application production source directory is absent: {directory}")
    sources, excluded = [], []
    for directory, path in sorted((directory, path) for directory in directories
                                   for path in directory.rglob("*.rs")):
        resolved = path.resolve(strict=True)
        if path.is_symlink() or not resolved.is_relative_to(directory.resolve()):
            raise ValueError(f"application source escapes its inventory: {path}")
        name = path.relative_to(root).as_posix()
        if audit := exclusions.get(name):
            actual_cfg = {source: DASHBOARD.digest(root / source) for source in audit["cfg_sources"]}
            if any(value != cfg_sources[source] for source, value in actual_cfg.items()):
                raise ValueError(f"Linux platform exclusion requires a fresh module reachability audit: {name}")
            excluded.append({"path": name, "sha256": DASHBOARD.digest(resolved),
                "reason": audit["reason"], "cfg_sources": actual_cfg})
        else:
            sources.append(resolved)
    if not sources or len(set(sources)) != len(sources):
        raise ValueError("application production source inventory is empty or duplicated")
    return sources, excluded


def source_scope(root=ROOT):
    return source_inventory(root)[0]


def source_identity(filename, root):
    path = Path(filename)
    return (path if path.is_absolute() else root / path).resolve()


def compiler_function_details(text):
    """Keep exact compiler filenames until each LLVM file has reconstructed."""
    result, records, filename, block = {}, {}, None, []

    def finish():
        rows = {fields[0]: tuple(fields) for line in block
                if len(fields := line.split()) == 7 and fields[0] not in ("Name", "TOTAL")}
        for (_path, name), detail in LINUX.function_report("".join(block)).items():
            key = filename, name
            if key in records and records[key] != rows[name]:
                raise ValueError(f"conflicting exact LLVM function detail: {key}")
            # LLVM normalizes source arguments, so selecting canonical and ../
            # names can repeat a table. Equal complete rows add no evidence.
            records[key] = rows[name]
            result[key] = detail

    for line in text.splitlines(keepends=True):
        if line.startswith("File '") and line.rstrip("\r\n").endswith("':"):
            finish()
            filename, block = line.rstrip("\r\n")[6:-2], []
        block.append(line)
    finish()
    return result


def missing_alias_functions(report, details, sources, root=ROOT):
    """Bind missing views to unique raw symbols before querying LLVM."""
    selected, missing, symbols = set(sources), [], {}
    for data in report["data"]:
        for function in data["functions"]:
            symbols.setdefault(function["name"], []).append(function)
            expanded = {row[6] for row in function["regions"] if row[7] == 1}
            primary = next((i for i in range(len(function["filenames"])) if i not in expanded), None)
            if primary is None:
                continue
            filename = function["filenames"][primary]
            if (source_identity(filename, root) not in selected
                    or (filename, function["name"]) in details):
                continue
            regions = [row for row in function["regions"] if row[5] == primary]
            code_counts = [row[4] for row in regions if row[7] == 0]
            category = ("uncovered" if not function["count"] else
                        "partial" if 0 in code_counts else "covered")
            missing.append({"category": category, "filename": filename,
                "symbol": function["name"], "function_count": function["count"],
                "primary_regions": regions})
    for item in missing:
        if len(symbols[item["symbol"]]) != 1:
            raise ValueError(f"ambiguous LLVM function view symbol: {item['symbol']}")
        if not item["primary_regions"]:
            raise ValueError(f"function missing its primary region: {item['symbol']}")
    return sorted(missing, key=lambda item: (item["filename"], item["symbol"]))


def compiler_function_views(text, requested):
    """Read LLVM's actual LineCoverageStats, including unmapped blank rows.

    show and report use the same per-function line iterator. Abbreviated counts
    retain only zero/nonzero truth here; exact execution counts stay in JSON.
    No source argument is used: report normalizes ../ aliases before selection.
    """
    expected = {item["symbol"]: item for item in requested}
    if len(expected) != len(requested):
        raise ValueError("ambiguous requested LLVM function view symbols")
    rows, symbol = {}, None
    for line in text.splitlines():
        if not line.strip():
            continue
        if line.endswith(":") and line[:-1] in expected:
            symbol = line[:-1]
            if symbol in rows:
                raise ValueError(f"duplicate LLVM function view: {symbol}")
            rows[symbol] = []
            continue
        match = re.fullmatch(r"\s*([0-9]+)\|([^|]*)\|(.*)", line)
        if symbol is None or match is None:
            raise ValueError(f"unexpected LLVM function view output: {line}")
        number, count = int(match[1]), match[2].strip()
        if count and count != "0" and not re.fullmatch(
                r"(?:[1-9][0-9]*|[1-9][0-9]{0,2}(?:\.[0-9]{1,2})?[kMGTPEZY])", count):
            raise ValueError(f"unsupported LLVM line count: {count}")
        rows[symbol].append({"line": number, "mapped": bool(count),
            "covered": bool(count and count != "0"), "display_count": count})
    if set(rows) != set(expected):
        raise ValueError(f"missing LLVM function views: {sorted(set(expected) - set(rows))}")
    details, evidence = {}, []
    for symbol, item in expected.items():
        regions = item["primary_regions"]
        first, last = min(row[0] for row in regions), max(row[2] for row in regions)
        numbers = [row["line"] for row in rows[symbol]]
        if numbers != list(range(first, last + 1)):
            raise ValueError(f"LLVM function view geometry differs: {symbol}: {numbers}")
        detail = {"count": sum(row["mapped"] for row in rows[symbol]),
            "covered": sum(row["covered"] for row in rows[symbol])}
        if not detail["count"]:
            raise ValueError(f"LLVM function view has no mapped lines: {symbol}")
        details[item["filename"], symbol] = detail
        evidence.append({**item, "lines": rows[symbol], "summary": detail})
    return details, evidence


def compiler_groups(functions, filename, details):
    # LLVM groups generic instantiations at their first definition location. Do
    # this separately for each exact filename before canonical source merging.
    groups = {}
    for function in functions:
        expanded = {row[6] for row in function["regions"] if row[7] == 1}
        primary = next((index for index in range(len(function["filenames"]))
                        if index not in expanded), None)
        if primary is None or function["filenames"][primary] != filename:
            continue
        regions = [row for row in function["regions"] if row[5] == primary]
        if not regions:
            raise ValueError(f"function missing its primary region: {function['name']}")
        detail = details.get((filename, function["name"]))
        if detail is None:
            raise ValueError(f"missing exact LLVM function detail: {filename}: {function['name']}")
        group = groups.setdefault(tuple(regions[0][:2]), {
            "lines": {"count": 0, "covered": 0}, "covered": False, "mappings": set()})
        for name in ("count", "covered"):
            group["lines"][name] = max(group["lines"][name], detail[name])
        group["covered"] |= function["count"] > 0
        group["mappings"].add(tuple(tuple(row[:4] + row[7:]) for row in regions))
    return groups


def application_summary(report, details, sources, root=ROOT):
    selected = set(sources)
    files, functions, aliases = {}, [], {path: [] for path in sources}
    for data in report["data"]:
        functions.extend(data["functions"])
        for item in data["files"]:
            filename = item["filename"]
            if filename in files:
                raise ValueError(f"duplicate exact coverage file: {filename}")
            files[filename] = item
            path = source_identity(filename, root)
            if path in selected:
                aliases[path].append(filename)
    missing = [str(path) for path, names in aliases.items() if not names]
    if missing:
        raise ValueError(f"missing production mappings: {missing}")
    summary = {"files": {}, "excluded": {}, "platform": "Linux x64", "threshold": 90,
        "scope": "all compiled rust/app/src production source, including main, dispatch and fallback",
        "compiler_mappings": {}, "compiler_filenames": {}}
    for path in sources:
        merged = {}
        for filename in sorted(aliases[path]):
            groups = compiler_groups(functions, filename, details)
            totals = LINUX.group_totals(groups)
            for metric in ("lines", "functions"):
                expected = {key: files[filename]["summary"][metric][key] for key in ("count", "covered")}
                if totals[metric] != expected:
                    raise ValueError(f"LLVM summary reconstruction differs: {filename}: {metric}")
            summary["compiler_mappings"][filename] = {
                "source": str(path.relative_to(root)), "reconstructed": totals}
            for location, group in groups.items():
                previous = merged.get(location)
                if previous is None:
                    merged[location] = {**group, "lines": dict(group["lines"])}
                else:
                    if (previous["mappings"] != group["mappings"]
                            or previous["lines"]["count"] != group["lines"]["count"]):
                        raise ValueError(f"incompatible compiler alias definition: {path}: {location}")
                    # The greatest per-definition covered-line count is a lower
                    # bound on coverage across aliases; never add denominators.
                    previous["lines"]["covered"] = max(
                        previous["lines"]["covered"], group["lines"]["covered"])
                    previous["covered"] |= group["covered"]
        tests = LINUX.test_lines(path.read_text(encoding="utf-8"))
        production = {loc: group for loc, group in merged.items() if loc[0] not in tests}
        totals = LINUX.group_totals(production)
        if not totals["lines"]["count"] or not totals["functions"]["count"]:
            raise ValueError(f"no production mappings outside tests: {path}")
        name = str(path.relative_to(root))
        summary["files"][name] = {**totals, "excluded_test_lines": sorted(tests),
            "sha256": DASHBOARD.digest(path),
            "partly_uncovered_functions": [list(loc) for loc, group in production.items()
                if group["lines"]["covered"] < group["lines"]["count"]],
            "uncovered_functions": [list(loc) for loc, group in production.items() if not group["covered"]]}
        summary["compiler_filenames"][name] = sorted(aliases[path])
    totals = {}
    for metric in ("lines", "functions"):
        count = sum(item[metric]["count"] for item in summary["files"].values())
        covered = sum(item[metric]["covered"] for item in summary["files"].values())
        totals[metric] = {"count": count, "covered": covered, "percent": covered * 100 / count}
    summary["groups"] = {"first_party": totals}
    summary["other_mapped_files"] = sorted(set(files) - set(summary["compiler_mappings"]))
    summary["filename_resolution"] = (
        "Every exact application compiler filename reconstructs before Path.resolve source merging. "
        "No basename, suffix, or foreign-checkout substitution is used. Same-location alias "
        "definitions must retain identical count-free primary regions and line denominators; "
        "covered lines use their conservative maximum and function execution uses logical OR. "
        "Unique uncovered alias definitions remain in the denominator.")
    summary["attribution"] = (
        "The complete export retains test, dependency, generated and macro mappings. "
        "Application and shared Go timezone src definition groups form this independent denominator; "
        "every inventoried application file must map and reconstruct exactly. "
        "Build scripts are build-tool source, outside the linked application scope.")
    return summary


def validate_http_replay(result, native):
    if (any(type(result.get(key)) is not int for key in ("total", "passed", "skipped"))
            or result["total"] != DASHBOARD.REQUESTS or result["passed"] != DASHBOARD.REQUESTS
            or result["skipped"] != 0 or result.get("failures") != []):
        raise ValueError("unchanged 337-request HTTP replay did not pass in full")
    fallback = result.get("fallback")
    if native:
        if (not isinstance(fallback, dict) or type(fallback.get("cases")) is not int
                or fallback["cases"] != 0 or type(fallback.get("total")) is not int
                or fallback["total"] != DASHBOARD.REQUESTS
                or type(fallback.get("rate")) not in (int, float) or fallback["rate"] != 0
                or fallback.get("names") != []):
            raise ValueError("native HTTP replay did not report all 337 cases with zero fallback")
    elif fallback is not None:
        raise ValueError("fresh Go HTTP replay unexpectedly reported fallback measurement")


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


class CoverageExporter:
    """Common exact LLVM reconstruction; each consumer declares its source scope."""

    coverage_scope = "all compiled rust/app/src production source, including main, dispatch and fallback"
    coverage_attribution = (
        "The complete export retains test, dependency, generated and macro mappings. "
        "Application and shared Go timezone src definition groups form this independent denominator; "
        "every inventoried application file must map and reconstruct exactly. "
        "Build scripts are build-tool source, outside the linked application scope.")
    coverage_limits = LIMITS
    coverage_stdout_suffix = ".log"
    coverage_timeout_suffix = "-timeout.log"

    def coverage_summary(self, report, details, sources):
        return application_summary(report, details, sources, ROOT)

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
        (self.run.state / ("coverage-export" + self.coverage_stdout_suffix)).unlink()
        arguments[1] = "report"
        report = json.loads(raw)
        filenames = sorted({item["filename"] for data in report["data"] for item in data["files"]
            if source_identity(item["filename"], ROOT) in set(sources)})
        self.write("coverage-function-filenames.json", filenames)
        details = self.command("coverage-functions", [*arguments, "--show-functions",
            "--show-branch-summary=false", "--show-mcdc-summary=false", "--use-color=false", *filenames])
        details = compiler_function_details(details.decode())
        missing = missing_alias_functions(report, details, sources, ROOT)
        diagnostic = {"missing_instantiations": len(missing), "queries": [],
            "accounting": "Exact raw JSON symbol/filename bindings and primary geometry; "
                "LLVM show mapped/zero/nonzero line rows, never rounded execution totals"}
        show_arguments = list(arguments)
        show_arguments[1] = "show"
        for start in range(0, len(missing), 32):
            batch = missing[start:start + 32]
            name = "coverage-alias-show-" + str(start // 32)
            # show discovers exact mapping filenames when no source paths
            # are supplied. report normalizes those paths and ignores name
            # filters, so it cannot supply the missing alias evidence.
            expression = "^(" + "|".join(re.escape(item["symbol"]) for item in batch) + ")$"
            argv = [*show_arguments, "--name-regex=" + expression,
                "--show-instantiations=false", "--show-expansions=false",
                "--show-line-counts=true", "--show-regions=false", "--use-color=false"]
            diagnostic["queries"].append({"name": name, "argv": list(map(str, argv)),
                "functions": batch, "timeout_seconds": 30,
                "phase": name + "-phase.json", "output": name + self.coverage_stdout_suffix,
                "partial_output_on_timeout": name + self.coverage_timeout_suffix})
        # Keep planned argv even if a timeout prevents Run.command's receipt.
        self.write("coverage-alias-diagnostic.json", diagnostic)
        views = []
        for query in diagnostic["queries"]:
            def read_views(query=query):
                output = self.command(query["name"], query["argv"], timeout=query["timeout_seconds"])
                parsed, evidence = compiler_function_views(output.decode(), query["functions"])
                details.update(parsed)
                views.extend(evidence)
            self.check(query["name"], read_views)
        self.write("coverage-alias-lines.json", views)
        # Every raw compiler filename must reconstruct against the complete
        # export before any alias denominator can be merged. Missing, timed out
        # or malformed views stay failures and cannot become canonical totals.
        summary = self.coverage_summary(report, details, sources)
        summary.update(objects=list(map(str, binaries)), profile_files=len(profiles),
            scope=self.coverage_scope, attribution=self.coverage_attribution, limits=self.coverage_limits)
        summary["filename_resolution"] = summary["filename_resolution"].replace("application compiler", "selected-source compiler")
        summary["llvm"] = self.command("coverage-llvm-version", [llvm / "llvm-cov", "--version"]).decode().strip()
        self.write("coverage-summary.json", summary)
        LINUX.enforce(summary)


class Qualification(CoverageExporter, DASHBOARD.Qualification):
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
        self.write("history-build.json", NATIVE_APP.HISTORY.capture(self.command, self.run.env))
        reference = super().fresh_go(self.reference.parent)
        self.write("history-timezone-oracle.json", NATIVE_APP.HISTORY.oracle(
            self.command, self.run.env, self.reference.parent))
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

    def replay(self, name, executable, environment=None, native=False):
        if not self.tool_valid:
            raise RuntimeError("replay tool identity was not verified")
        if executable is None:
            raise ValueError("HTTP replay prerequisite executable did not build")
        # Keep the dashboard corpus isolation, but validate the native app's
        # measured fallback report separately from the genuine Go observation.
        with tempfile.TemporaryDirectory(prefix="application-http-replay-", dir=ROOT / ".tmp") as directory:
            project = Path(directory)
            copied = project / "rust/app-cases"
            shutil.copytree(DASHBOARD.BASELINE, copied)
            before = {str(path.relative_to(copied)): DASHBOARD.digest(path)
                for path in copied.rglob("*") if path.is_file() and path.name != "replay-report.md"}
            build = shlex.join(["bun", str(ROOT / "rust/reference/http-run.mjs"), str(executable), "{port}"])
            try:
                output = self.command(name, [self.tool, "app", "replay", project, "--build", build, "--json"],
                    timeout=600, env=environment)
                validate_http_replay(json.loads(output), native)
            finally:
                output = self.stdout(name)
                if output:
                    (self.run.state / (name + "-result.json")).write_bytes(output)
                report = copied / "replay-report.md"
                if report.exists():
                    shutil.copyfile(report, self.run.state / (name + "-report.md"))
                after = {str(path.relative_to(copied)): DASHBOARD.digest(path)
                    for path in copied.rglob("*") if path.is_file() and path.name != "replay-report.md"}
                if before != after:
                    raise ValueError("replay changed its copied original inputs or expectations")

    def native_http_replay(self, candidate):
        environment = dict(self.run.env,
            CRON_PERSON_GO_REFERENCE=str(self.run.state / "absent-http-go-reference"))
        # HTTP replay overrides FALLBACK_LOG with its own server-owned trap.
        # validate_http_replay requires that actual measurement for all 337
        # requests; an unrelated outer file is neither created nor evidence.
        self.replay("native-http-replay", candidate, environment, native=True)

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


    def coverage(self, reference):
        (ROOT / ".tmp").mkdir(exist_ok=True)
        sources, excluded = source_inventory()
        self.write("coverage-source-scope.json", {"platform": "linux", "threshold": 90,
            "sources": {str(path.relative_to(ROOT)): DASHBOARD.digest(path) for path in sources},
            "build_tool_source": ["rust/app/build.rs", "rust/app/build_version.rs"],
            "omitted_application_files": excluded})
        with LINUX.coverage_profile_directory(self.run.state, ROOT / ".tmp") as scratch:
            before = self.run.env
            self.run.env = dict(before, CARGO_INCREMENTAL="0",
                RUSTC_WRAPPER=str(ROOT / "rust/reference/application-coverage-rustc.py"),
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
