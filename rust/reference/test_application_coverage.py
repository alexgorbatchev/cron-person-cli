"""Coverage accounting and real controller cleanup contracts, without Rust builds.

Synthetic LLVM records test the accounting boundary only. Python subprocesses test
supervision; neither is replacement evidence for application behavior or coverage.
"""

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
        details[path, name] = {"count": lines, "covered": covered}
    return {"data": [{"files": files, "functions": functions}]}, details


class ApplicationCoverageContracts(unittest.TestCase):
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
