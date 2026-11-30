"""Coverage accounting and real controller cleanup contracts, without Rust builds.

Synthetic LLVM records test the accounting boundary only. Python subprocesses test
supervision; neither is replacement evidence for application behavior or coverage.
"""

import copy
import gzip
import importlib.util
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
import zipfile


SPEC = importlib.util.spec_from_file_location(
    "application_coverage", Path(__file__).with_name("application-coverage.py"))
COVERAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COVERAGE)


def llvm_fixture(rows):
    files, functions, details = [], [], {}
    for path, lines, covered in rows:
        name = "symbol_" + str(len(files))
        files.append({"filename": str(path), "summary": {
            "lines": {"count": lines, "covered": covered},
            "functions": {"count": 1, "covered": int(covered > 0)},
        }})
        functions.append({"name": name, "count": int(covered > 0),
            "filenames": [str(path)], "regions": [[1, 1, lines, 2, int(covered > 0), 0, 0, 0]]})
        details[str(path), name] = {"count": lines, "covered": covered}
    return {"data": [{"files": files, "functions": functions}]}, details


class ApplicationCoverageContracts(unittest.TestCase):
    def test_exact_aliases_reconstruct_before_conservative_source_merge(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 14)
            alias = root / "rust/app/tests/../src/cli.rs"
            report, details = llvm_fixture([(source, 10, 7), (alias, 10, 2)])
            # A definition present only in the alias stays uncovered. Covered
            # instantiations of another definition cannot erase it or its lines.
            second = report["data"][0]["files"][1]["summary"]
            second["lines"]["count"] += 4
            second["functions"]["count"] += 1
            report["data"][0]["functions"].append({"name": "alias_only", "count": 0,
                "filenames": [str(alias)], "regions": [[11, 1, 14, 2, 0, 0, 0, 0]]})
            details[str(alias), "alias_only"] = {"count": 4, "covered": 0}
            summary = COVERAGE.application_summary(report, details, [source], root)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], 14)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["covered"], 7)
            self.assertEqual(summary["groups"]["first_party"]["functions"]["count"], 2)
            self.assertEqual(summary["files"]["rust/app/src/cli.rs"]["uncovered_functions"], [[11, 1]])
            self.assertEqual(set(summary["compiler_mappings"]), {str(source), str(alias)})
            with self.assertRaisesRegex(ValueError, "below 90"):
                COVERAGE.LINUX.enforce(summary)
            missing = dict(details)
            del missing[str(alias), "symbol_1"]
            with self.assertRaisesRegex(ValueError, "missing exact LLVM function detail"):
                COVERAGE.application_summary(report, missing, [source], root)
            bad = copy.deepcopy(report)
            bad["data"][0]["files"][1]["summary"]["lines"]["covered"] += 1
            with self.assertRaisesRegex(ValueError, "reconstruction differs"):
                COVERAGE.application_summary(bad, details, [source], root)
            bad = copy.deepcopy(report)
            bad["data"][0]["functions"][1]["regions"][0][3] += 1
            with self.assertRaisesRegex(ValueError, "incompatible compiler alias definition"):
                COVERAGE.application_summary(bad, details, [source], root)

    def test_alias_execution_merges_but_missing_and_foreign_sources_do_not(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/output.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 10)
            alias = root / "rust/app/tests/../src/output.rs"
            foreign = root / "foreign/rust/app/src/output.rs"
            report, details = llvm_fixture([(source, 10, 0), (alias, 10, 8), (foreign, 10, 10)])
            summary = COVERAGE.application_summary(report, details, [source], root)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], 10)
            self.assertEqual(summary["groups"]["first_party"]["lines"]["covered"], 8)
            self.assertEqual(summary["groups"]["first_party"]["functions"]["covered"], 1)
            self.assertEqual(summary["other_mapped_files"], [str(foreign)])
            report["data"][0]["files"] = [report["data"][0]["files"][2]]
            with self.assertRaisesRegex(ValueError, "missing production mappings"):
                COVERAGE.application_summary(report, details, [source], root)

    def test_function_details_keep_aliases_and_merge_only_equal_complete_r2_rows(self):
        canonical = "/home/runner/work/cron-person-cli/cron-person-cli/rust/app/src/cli.rs"
        alias = canonical.replace("/src/", "/tests/../src/")
        # Same raw symbol may occur in separate LLVM files. Resolving first
        # conflates these two valid instantiations and loses their line evidence.
        text = (f"File '{canonical}':\nName Regions Miss Cover Lines Miss Cover\n"
                "symbol 4 0 100.00% 3 0 100.00%\nTOTAL 4 0 100.00% 3 0 100.00%\n\n"
                f"File '{alias}':\nName Regions Miss Cover Lines Miss Cover\n"
                "symbol 4 4 0.00% 3 3 0.00%\nTOTAL 4 4 0.00% 3 3 0.00%\n")
        details = COVERAGE.compiler_function_details(text)
        self.assertEqual(details[canonical, "symbol"], {"count": 3, "covered": 3})
        self.assertEqual(details[alias, "symbol"], {"count": 3, "covered": 0})
        self.assertEqual(COVERAGE.compiler_function_details(text + text), details)
        # A repeat with equal line totals but different region evidence must
        # fail too. Reducing rows to line totals before checking loses this.
        for changed in ("symbol 5 0 100.00% 3 0 100.00%",
                        "symbol 4 1 75.00% 3 0 100.00%",
                        "symbol 4 0 99.99% 3 0 100.00%",
                        "symbol 4 0 100.00% 4 0 100.00%",
                        "symbol 4 0 100.00% 3 1 66.67%",
                        "symbol 4 0 100.00% 3 0 99.99%"):
            repeated = f"File '{canonical}':\n{changed}\n"
            with self.subTest(changed=changed), self.assertRaisesRegex(
                    ValueError, "conflicting exact LLVM function detail"):
                COVERAGE.compiler_function_details(text + repeated)
        # The shared parser still rejects ambiguous duplicate rows inside one
        # table; equality across independently repeated tables is the R2 case.
        with self.assertRaisesRegex(ValueError, "duplicate LLVM function"):
            COVERAGE.compiler_function_details(
                f"File '{canonical}':\nsymbol 4 0 100.00% 3 0 100.00%\n"
                "symbol 4 0 100.00% 3 0 100.00%\n")

    def test_export_requests_alias_function_details_and_retains_complete_report(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n")
            alias = root / "rust/app/tests/../src/cli.rs"
            report, _ = llvm_fixture([(source, 1, 1), (alias, 1, 0)])

            class FixtureQualification(COVERAGE.Qualification):
                def command(self, name, argv, timeout=900, env=None):
                    if name == "coverage-sysroot":
                        return str(root / "sysroot").encode()
                    if name == "coverage-export":
                        output = json.dumps(report).encode()
                        (self.run.state / "coverage-export.log").write_bytes(output)
                        return output
                    if name == "coverage-functions":
                        self.requested_filenames = [str(arg) for arg in argv]
                        # Match the observed LLVM boundary: source arguments
                        # select exact filenames, not their canonical aliases.
                        selected = []
                        for index, path in enumerate((source, alias)):
                            if str(path) in argv:
                                missed = index
                                percent = "100.00%" if not missed else "0.00%"
                                selected.append(f"File '{path}':\nsymbol_{index} 1 {missed} {percent} 1 {missed} {percent}\n")
                        return "\n".join(selected).encode()
                    if name == "coverage-llvm-version":
                        return b"LLVM fixture: accounting boundary only"
                    if name != "coverage-merge":
                        raise AssertionError(f"unexpected command: {name}")
                    return b""

            qualification = FixtureQualification(root / "evidence", root / "tool")
            scratch = root / "profiles"
            scratch.mkdir()
            (scratch / "child.profraw").write_bytes(b"profile fixture: not native evidence")
            binary = root / "binary"
            binary.write_bytes(b"object fixture: not executable")
            with patch.object(COVERAGE, "ROOT", root):
                qualification.export(scratch, {"fixture": binary}, [source])
            self.assertIn(str(alias), qualification.requested_filenames)
            saved = json.loads((qualification.run.state / "coverage-summary.json").read_text())
            self.assertEqual(saved["groups"]["first_party"]["lines"]["count"], 1)
            self.assertEqual(len(saved["compiler_mappings"]), 2)
            retained = gzip.decompress((qualification.run.state / "coverage.json.gz").read_bytes())
            self.assertEqual(json.loads(retained), report)

    def test_missing_alias_views_are_bounded_independent_diagnostics_not_line_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/cli.rs"
            source.parent.mkdir(parents=True)
            (root / "rust/app/tests").mkdir()
            source.write_text("fn production() {}\n" * 5)
            alias = root / "rust/app/tests/../src/cli.rs"
            report, _ = llvm_fixture([(source, 1, 1), (alias, 4, 2)])
            report["data"][0]["functions"] = report["data"][0]["functions"][:1]
            # Match R2's raw JSON shape: distinct alias symbols, ordinary code
            # regions, real execution counters, and no alias function table.
            for category, count, counters in (("covered", 3, [3]),
                                                ("partial", 2, [2, 0]),
                                                ("uncovered", 0, [0])):
                report["data"][0]["functions"].append({
                    "name": "_R_alias_" + category + "$", "count": count,
                    "filenames": [str(alias)], "regions": [
                        [i + 2, 1, i + 2, 8, value, 0, 0, 0]
                        for i, value in enumerate(counters)]})

            class FixtureQualification(COVERAGE.Qualification):
                def command(self, name, argv, timeout=900, env=None):
                    if name == "coverage-sysroot":
                        return str(root / "sysroot").encode()
                    if name == "coverage-export":
                        output = json.dumps(report).encode()
                        (self.run.state / "coverage-export.log").write_bytes(output)
                        return output
                    if name == "coverage-functions":
                        # R2 prints canonical tables again for ../ arguments.
                        block = f"File '{source}':\nsymbol_0 1 0 100.00% 1 0 100.00%\n"
                        return (block + block).encode()
                    if name.startswith("coverage-alias-show-"):
                        self.views.append((name, [str(arg) for arg in argv], timeout))
                        (self.run.state / (name + ".log")).write_bytes(
                            b"diagnostic fixture, not LLVM coverage evidence\n")
                        if name.endswith("covered") and not name.endswith("uncovered"):
                            raise subprocess.TimeoutExpired(argv, timeout,
                                output=b"partial diagnostic fixture\n", stderr=b"fixture timeout\n")
                        return b"diagnostic fixture"
                    if name != "coverage-merge":
                        raise AssertionError(f"unexpected command: {name}")
                    return b""

            qualification = FixtureQualification(root / "evidence", root / "unused-tool")
            qualification.views = []
            scratch = root / "profiles"
            scratch.mkdir()
            (scratch / "child.profraw").write_bytes(b"profile fixture, not native evidence")
            binary = root / "binary"
            binary.write_bytes(b"object fixture, not executable")
            with patch.object(COVERAGE, "ROOT", root), self.assertRaisesRegex(
                    ValueError, "missing exact LLVM function detail"):
                qualification.export(scratch, {"fixture": binary}, [source])
            diagnostic = json.loads((qualification.run.state / "coverage-alias-diagnostic.json").read_text())
            self.assertEqual(diagnostic["missing_instantiations"], 3)
            self.assertEqual(diagnostic["categories_without_sample"], [])
            self.assertEqual([item["filename"] for item in diagnostic["samples"]], [str(alias)] * 3)
            self.assertEqual([item["category"] for item in diagnostic["samples"]],
                             ["covered", "partial", "uncovered"])
            for item in diagnostic["samples"]:
                query = item["query"]
                self.assertEqual(query["timeout_seconds"], 30)
                phase = json.loads((qualification.run.state / query["phase"]).read_text())
                self.assertEqual(phase["name"], query["name"])
                self.assertEqual(phase["status"], "failed" if item["category"] == "covered" else "passed")
                if item["category"] == "covered":
                    self.assertEqual(phase["type"], "TimeoutExpired")
                    self.assertEqual((qualification.run.state / query["partial_output_on_timeout"]).read_bytes(),
                        b"partial diagnostic fixture\n\n--- stderr ---\nfixture timeout\n")
            self.assertEqual(len(qualification.views), 3)
            for name, arguments, timeout in qualification.views:
                category = name.removeprefix("coverage-alias-show-")
                self.assertEqual(arguments[1], "show")
                self.assertIn("--name-regex=^_R_alias_" + category + r"\$$", arguments)
                self.assertNotIn(str(source), arguments)
                self.assertNotIn(str(alias), arguments)
                self.assertEqual(timeout, 30)
                self.assertTrue((qualification.run.state / (name + ".log")).is_file())
            self.assertEqual([item["name"] for item in qualification.failures],
                             ["coverage-alias-show-covered"])
            self.assertFalse((qualification.run.state / "coverage-summary.json").exists())
            self.assertEqual(json.loads(gzip.decompress(
                (qualification.run.state / "coverage.json.gz").read_bytes())), report)

    def test_r1_http_schema_requires_full_replay_and_both_zero_fallback_measurements(self):
        result = {"build": ["bun", "http-run.mjs", "cron-person", "{port}"],
            "passed": 337, "total": 337, "skipped": 0, "failures": [],
            "fallback": {"cases": 0, "total": 337, "rate": 0.0, "names": []},
            "report": "owned/rust/app-cases/replay-report.md"}
        COVERAGE.validate_http_replay(result, native=True)
        original = dict(result, fallback=None)
        COVERAGE.validate_http_replay(original, native=False)
        with self.assertRaises(ValueError):
            COVERAGE.validate_http_replay(result, native=False)
        for key, value in (("passed", 336), ("total", 336), ("skipped", 1), ("skipped", False),
                           ("failures", ["changed bytes"]), ("failures", None), ("fallback", None)):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, **{key: value}), native=True)
        for key, value in (("cases", 1), ("cases", False), ("total", 0), ("total", 336),
                           ("rate", 0.01), ("names", ["fallback-case"]), ("names", None)):
            with self.subTest(fallback_key=key, value=value), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, fallback=dict(result["fallback"],
                    **{key: value})), native=True)
        for key in result["fallback"]:
            fallback = dict(result["fallback"])
            del fallback[key]
            with self.subTest(missing=key), self.assertRaises(ValueError):
                COVERAGE.validate_http_replay(dict(result, fallback=fallback), native=True)

        class FixtureQualification(COVERAGE.Qualification):
            measurement = b""

            def replay(self, name, executable, environment=None, native=False):
                self.assert_native = native
                COVERAGE.validate_http_replay(result, native)
                if self.measurement is not None:
                    Path(environment["RUST_ANYTHING_FALLBACK_LOG"]).write_bytes(self.measurement)

        with tempfile.TemporaryDirectory() as directory:
            qualification = FixtureQualification(Path(directory) / "evidence", Path(directory) / "tool")
            qualification.native_http_replay(Path(directory) / "candidate")
            self.assertTrue(qualification.assert_native)
            for measurement in (b"actual-fallback\n", None):
                qualification.measurement = measurement
                with self.subTest(measurement=measurement), self.assertRaisesRegex(ValueError, "zero Go fallbacks"):
                    qualification.native_http_replay(Path(directory) / "candidate")

    def test_http_replay_keeps_original_corpus_and_failed_reports(self):
        result = {"passed": 337, "total": 337, "skipped": 0, "failures": [],
            "fallback": {"cases": 0, "total": 337, "rate": 0.0, "names": []}}

        class FixtureQualification(COVERAGE.Qualification):
            change_corpus = False

            def command(self, name, argv, timeout=900, env=None):
                copied = Path(argv[3]) / "rust/app-cases"
                (copied / "replay-report.md").write_text("actual boundary report\n")
                if self.change_corpus:
                    (copied / "case.toml").write_text("changed expectation\n")
                output = json.dumps(result).encode()
                (self.run.state / (name + ".log")).write_bytes(output + b"\n--- stderr ---\n")
                return output

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            baseline = root / "baseline"
            baseline.mkdir()
            (baseline / "case.toml").write_text("original expectation\n")
            (root / ".tmp").mkdir()
            qualification = FixtureQualification(root / "evidence", root / "tool")
            with patch.object(COVERAGE, "ROOT", root), patch.object(COVERAGE.DASHBOARD, "BASELINE", baseline):
                with self.assertRaisesRegex(RuntimeError, "identity was not verified"):
                    qualification.replay("unverified", root / "candidate", native=True)
                qualification.tool_valid = True
                qualification.replay("native", root / "candidate", native=True)
                self.assertEqual((baseline / "case.toml").read_text(), "original expectation\n")
                qualification.change_corpus = True
                with self.assertRaisesRegex(ValueError, "changed its copied original"):
                    qualification.replay("changed", root / "candidate", native=True)
                self.assertEqual(json.loads((qualification.run.state / "changed-result.json").read_bytes()), result)
                self.assertEqual((qualification.run.state / "changed-report.md").read_text(), "actual boundary report\n")
                self.assertEqual(list((root / ".tmp").iterdir()), [])

    def test_uncovered_front_door_cannot_be_masked_by_covered_dependencies(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "rust/app/src"
            app.mkdir(parents=True)
            main, original = app / "main.rs", app / "original.rs"
            main.write_text("fn main() {}\n")
            original.write_text("pub fn run() {\n" + "\n" * 8 + "}\n")
            dependency = root / "rust/runner-rs/src/runner.rs"
            dependency.parent.mkdir(parents=True)
            dependency.write_text("pub fn run() {}\n")
            report, details = llvm_fixture([(main, 1, 1), (original, 10, 0), (dependency, 500, 500)])
            sources = COVERAGE.source_scope(root)
            summary = COVERAGE.application_summary(report, details, sources, root)
            self.assertEqual(summary["groups"]["first_party"]["lines"], {
                "count": 11, "covered": 1, "percent": 100 / 11})
            self.assertEqual(summary["other_mapped_files"], [str(dependency)])
            with self.assertRaisesRegex(ValueError, "below 90"):
                COVERAGE.LINUX.enforce(summary)
            # Missing fallback mappings must fail, rather than reduce the denominator.
            report["data"][0]["files"] = report["data"][0]["files"][:1]
            with self.assertRaisesRegex(ValueError, "missing production mappings"):
                COVERAGE.application_summary(report, details, sources, root)

    def test_inconsistent_llvm_totals_are_not_accepted_as_coverage(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "rust/app/src/main.rs"
            source.parent.mkdir(parents=True)
            source.write_text("fn main() {}\n")
            report, details = llvm_fixture([(source, 1, 1)])
            report["data"][0]["files"][0]["summary"]["functions"]["count"] = 2
            with self.assertRaisesRegex(ValueError, "reconstruction differs"):
                COVERAGE.application_summary(report, details, [source], root)

    @unittest.skipUnless(os.name == "posix", "Linux coverage source containment")
    def test_inventory_includes_nested_dispatch_and_rejects_symlink_escape(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "rust/app/src"
            (app / "units").mkdir(parents=True)
            for name in ("main.rs", "original.rs", "units/mod.rs"):
                (app / name).write_text("fn production() {}\n")
            self.assertEqual(len(COVERAGE.source_scope(root)), 3)
            outside = root / "outside.rs"
            outside.write_text("fn outside() {}\n")
            (app / "escaped.rs").symlink_to(outside)
            with self.assertRaisesRegex(ValueError, "escapes its inventory"):
                COVERAGE.source_scope(root)

    def test_all_raw_profiles_survive_including_empty_and_corrupt_children(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scratch, state = root / "scratch", root / "state"
            scratch.mkdir()
            state.mkdir()
            values = {"normal.profraw": b"profile-fixture", "empty.profraw": b"", "bad.profraw": b"bad"}
            for name, data in values.items():
                (scratch / name).write_bytes(data)
            profiles = COVERAGE.retain_profiles(state, scratch)
            self.assertEqual({path.name for path in profiles}, set(values))
            with zipfile.ZipFile(state / "coverage-raw-profiles.zip") as archive:
                for name, data in values.items():
                    self.assertEqual(archive.read(name), data)
                records = json.loads(archive.read("coverage-profiles.json"))
                self.assertEqual({item["name"]: item["bytes"] for item in records},
                                 {name: len(data) for name, data in values.items()})

    def test_failed_real_suite_still_exports_denominator_and_cannot_become_success(self):
        class FixtureQualification(COVERAGE.Qualification):
            def consumers(self, _reference):
                self.check("fixture-suite", lambda: self.command("fixture-suite",
                    [sys.executable, "-c", "raise SystemExit(7)"]))
                Path(self.run.env["LLVM_PROFILE_FILE"].replace("%p", "fixture")).write_bytes(b"fixture")
                return {}

            def export(self, scratch, _paths, _sources):
                COVERAGE.retain_profiles(self.run.state, scratch)
                self.write("coverage-summary.json", {"fixture_denominator_exported": True})

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            qualification = FixtureQualification(root / "evidence", root / "unused-tool")
            qualification.coverage(None)
            result = json.loads((qualification.run.state / "coverage-summary.json").read_text())
            self.assertTrue(result["fixture_denominator_exported"])
            self.assertEqual([item["name"] for item in qualification.failures], ["fixture-suite"])
            self.assertEqual(qualification.run.results[0]["exit"], 7)

    @unittest.skipUnless(os.name == "posix", "native Linux coverage signal contract")
    def test_sigterm_reaps_consumer_retains_profiles_and_removes_owned_scratch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = root / "cancel.py"
            controller = Path(__file__).with_name("application-coverage.py").resolve()
            script.write_text("\n".join((
                "import importlib.util,json,os,pathlib,sys,tempfile",
                f"spec=importlib.util.spec_from_file_location('coverage',{str(controller)!r})",
                "app=importlib.util.module_from_spec(spec);spec.loader.exec_module(app)",
                "class FixtureQualification(app.Qualification):",
                " def qualify(self):",
                "  with app.LINUX.coverage_profile_directory(self.run.state,self.run.state.parent) as scratch:",
                "   self.write('owned-scratch.json',str(scratch))",
                "   (scratch/'child.profraw').write_bytes(b'child-profile-fixture')",
                "   program=\"import os,pathlib,time;pathlib.Path('ready.pid').write_text(str(os.getpid()));time.sleep(60)\"",
                "   with self.run.child([sys.executable,'-c',program],cwd=self.run.state) as child:",
                "    child.wait(timeout=30)",
                "  return []",
                "app.Qualification=FixtureQualification",
                "raise SystemExit(app.main())",
                "")))
            evidence = root / "evidence"
            child = subprocess.Popen([sys.executable, script, "--evidence", evidence, "--tool", script],
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            consumer = None
            try:
                ready = evidence / "ready.pid"
                deadline = time.monotonic() + 5
                while not ready.exists() or not ready.read_text():
                    self.assertIsNone(child.poll())
                    if time.monotonic() >= deadline:
                        self.fail("coverage consumer never became ready")
                    time.sleep(0.01)
                consumer = int(ready.read_text())
                child.send_signal(signal.SIGTERM)
                _, error = child.communicate(timeout=7)
                self.assertNotEqual(child.returncode, 0)
                self.assertIn(b"cancelled by signal", error)
                with self.assertRaises(ProcessLookupError):
                    os.kill(consumer, 0)
                scratch = Path(json.loads((evidence / "owned-scratch.json").read_text()))
                self.assertFalse(scratch.exists())
                with zipfile.ZipFile(evidence / "coverage-failed-profiles.zip") as archive:
                    self.assertEqual(archive.read("child.profraw"), b"child-profile-fixture")
            finally:
                for pid in (consumer, child.pid):
                    if pid is not None:
                        try:
                            os.killpg(pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                child.communicate(timeout=5)

    def test_successful_consumer_finishes_its_exit_profile_before_cleanup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            qualification = COVERAGE.Qualification(root / "evidence", root / "unused-tool")
            profile = root / "exit.profraw"
            program = ("import atexit,pathlib,sys;"
                       f"atexit.register(lambda:pathlib.Path({str(profile)!r}).write_bytes(b'finished'));"
                       "sys.stdout.write('ready\\n');sys.stdout.flush();sys.stdin.buffer.read()")
            with COVERAGE.LINUX.coverage_exit_barrier(qualification.run):
                with qualification.run.child([sys.executable, "-c", program]) as child:
                    self.assertEqual(child.stdout.readline(), b"ready\n")
            self.assertEqual(profile.read_bytes(), b"finished")
            exits = json.loads((qualification.run.state / "coverage-consumer-exits.json").read_text())
            self.assertEqual([item["exit"] for item in exits], [0])

    def test_existing_evidence_cannot_reuse_stale_profiles_or_results(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, "invocation-owned and new"):
                COVERAGE.Qualification(Path(directory), Path(directory) / "unused-tool")


if __name__ == "__main__":
    unittest.main()
