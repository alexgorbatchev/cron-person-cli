"""Hermetic coverage accounting and Cargo artifact protocol checks; no builds."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

SPEC = importlib.util.spec_from_file_location("qualification", Path(__file__).with_name("linux-qualification.py"))
Q = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(Q)


def function(path, name, line, count=1, column=1):
    return {"name": name, "count": count, "filenames": [str(path)],
            "regions": [[line, column, line, column + 1, count, 0, 0, 0]]}


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.path = self.root / "src/native.rs"
        self.path.parent.mkdir()
        self.path.write_text("fn native() {}\n", encoding="utf-8")

    def report(self, functions, details, count, covered, function_count=None, function_covered=None):
        file = {"filename": str(self.path), "summary": {
            "lines": {"count": count, "covered": covered},
            "functions": {"count": function_count if function_count is not None else len(functions),
                          "covered": function_covered if function_covered is not None else
                                     sum(f["count"] > 0 for f in functions)}}}
        return {"data": [{"files": [file], "functions": functions}]}, details

    def summarize(self, pair, paths=None):
        return Q.coverage_summary(*pair, paths or [self.path], {}, self.root)

    def test_missing_expected_production_file_fails(self):
        with self.assertRaisesRegex(ValueError, "missing production mappings"):
            self.summarize(({"data": [{"files": [], "functions": []}]}, {}))

    def test_zero_hit_production_file_remains_in_denominator(self):
        pair = self.report([function(self.path, "never", 1, 0)],
                           {(self.path, "never"): {"count": 8, "covered": 0}}, 8, 0)
        summary = self.summarize(pair)
        self.assertEqual(summary["groups"]["first_party"]["lines"]["count"], 8)
        self.assertEqual(summary["groups"]["first_party"]["functions"]["covered"], 0)
        with self.assertRaisesRegex(ValueError, "below 90%"):
            Q.enforce(summary)

    def test_inline_tests_cannot_make_uncovered_production_pass(self):
        self.path.write_text("fn native() {}\n#[cfg(test)]\nmod tests {\n#[test] fn check() {}\n}\n")
        pair = self.report([function(self.path, "never", 1, 0), function(self.path, "check", 4)],
            {(self.path, "never"): {"count": 1, "covered": 0},
             (self.path, "check"): {"count": 99, "covered": 99}}, 100, 99)
        summary = self.summarize(pair)
        self.assertEqual(summary["groups"]["first_party"]["lines"],
                         {"count": 1, "covered": 0, "percent": 0})
        with self.assertRaisesRegex(ValueError, "below 90%"):
            Q.enforce(summary)

    def test_test_only_mapping_cannot_stand_in_for_production(self):
        self.path.write_text("fn native() {}\n#[cfg(test)]\nmod tests { fn check() {} }\n")
        pair = self.report([function(self.path, "check", 3)],
                           {(self.path, "check"): {"count": 1, "covered": 1}}, 1, 1)
        with self.assertRaisesRegex(ValueError, "no production mappings outside tests"):
            self.summarize(pair)

    def test_generic_instantiations_merge_but_closure_overlap_counts(self):
        functions = [function(self.path, "generic_u8", 1, 0),
                     function(self.path, "generic_u64", 1),
                     function(self.path, "closure", 1, column=20)]
        details = {(self.path, "generic_u8"): {"count": 10, "covered": 0},
                   (self.path, "generic_u64"): {"count": 10, "covered": 9},
                   (self.path, "closure"): {"count": 2, "covered": 2}}
        summary = self.summarize(self.report(functions, details, 12, 11, 2, 2))
        self.assertEqual(summary["groups"]["native"]["lines"]["count"], 12)
        Q.enforce(summary)

    def test_llvm_summary_disagreement_fails_closed(self):
        pair = self.report([function(self.path, "native", 1)],
                           {(self.path, "native"): {"count": 2, "covered": 2}}, 3, 3)
        with self.assertRaisesRegex(ValueError, "LLVM summary reconstruction differs"):
            self.summarize(pair)

    def test_missing_function_detail_fails(self):
        with self.assertRaisesRegex(ValueError, "missing LLVM function detail"):
            self.summarize(self.report([function(self.path, "native", 1)], {}, 1, 1))

    def test_function_threshold_is_enforced_independently(self):
        functions = [function(self.path, f"f{i}", i + 1, int(i < 9)) for i in range(10)]
        details = {(self.path, f["name"]): {"count": 10, "covered": 10} for f in functions}
        summary = self.summarize(self.report(functions, details, 100, 100))
        Q.enforce(summary)
        summary["groups"]["native"]["functions"]["covered"] = 8
        with self.assertRaisesRegex(ValueError, "below 90%"):
            Q.enforce(summary)

    def test_native_threshold_cannot_be_hidden_by_adapter_coverage(self):
        summary = {"groups": {"first_party": {"lines": {"count": 100, "covered": 99}},
                              "native": {"lines": {"count": 10, "covered": 8}}}}
        with self.assertRaisesRegex(ValueError, "below 90%"):
            Q.enforce(summary)

    def test_scope_keeps_adapter_and_unhit_files_but_excludes_generated(self):
        directory = self.root / "rust/runner-rs/src"
        directory.mkdir(parents=True)
        for name in ("entry.rs", "lib.rs", "wire.rs", "port.rs", "runner.rs", "windows_shell.rs"):
            (directory / name).write_text("fn never() {}\n")
        paths, excluded = Q.source_scope("runner", self.root)
        self.assertEqual({p.name for p in paths}, {"port.rs", "runner.rs"})
        self.assertIn("Windows-only", excluded["windows_shell.rs"])


class ProtocolTests(unittest.TestCase):
    def test_frozen_calls_preserve_order_duplicates_and_unicode_line_separators(self):
        row = {"fn": "Text", "args": ["a\u2028b\u2029c"], "ok": "literal"}
        frozen = ((json.dumps(row, ensure_ascii=False) + "\n") * 2).encode()
        inputs = Q.recording_inputs(frozen)
        rows = [json.loads(line) for line in inputs.split(b"\n") if line]
        self.assertEqual(rows, [{"fn": "Text", "args": row["args"]}] * 2)
        self.assertEqual(Q.verify_fresh_recordings(frozen, frozen, frozen)["cases"], 2)

    def test_different_original_bytes_and_missing_outcomes_fail(self):
        frozen = b'{"fn":"Text","args":[],"ok":"x"}\n'
        for first, second in ((frozen.replace(b'"x"', b'"y"'), frozen),
                              (frozen, frozen.rstrip()), (b"", frozen)):
            with self.assertRaisesRegex(ValueError, "differ from the frozen"):
                Q.verify_fresh_recordings(frozen, first, second)
        for data in (b"", b'{"fn":"Text","args":[]}\n',
                     b'{"fn":"Text","args":[],"ok":0,"error":"bad"}\n'):
            with self.assertRaises(ValueError):
                Q.recording_inputs(data)

    def test_failed_real_record_command_preserves_partial_cases_and_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            crate = root / "rust/crontab-rs"
            state = root / "evidence"
            crate.mkdir(parents=True)
            state.mkdir()
            frozen = b'{"fn":"Text","args":[],"ok":"x"}\n'
            (crate / "cases.jsonl").write_bytes(frozen)
            (crate / "recorded-from.json").write_text('{"fingerprint":"before"}\n')
            partial = b'{"fn":"Text","args":[],"error":"partial"}\n'

            def failed_record(*args, **kwargs):
                (crate / "cases.jsonl").write_bytes(partial)
                raise RuntimeError("original timed out")

            qualification = Q.Qualification.__new__(Q.Qualification)
            qualification.args = argparse.Namespace(unit="crontab", tool=Path("/owned/tool"))
            qualification.run = argparse.Namespace(state=state, command=failed_record)
            with mock.patch.object(Q, "ROOT", root):
                with self.assertRaisesRegex(RuntimeError, "original timed out"):
                    qualification.refresh()
            self.assertEqual((state / "frozen-original.jsonl").read_bytes(), frozen)
            self.assertEqual((state / "original-1-cases.jsonl").read_bytes(), partial)
            self.assertFalse((state / "fresh-originals.json").exists())

    def test_recorded_home_preserves_actual_toolchains_and_go_caches(self):
        environment = {"HOME": "/home/runner", "PATH": "/bin", "GOCACHE": "/old"}
        actual = {"GOCACHE": "/cache/go-build", "GOMODCACHE": "/cache/modules",
                  "GOPATH": "/home/runner/go"}
        controlled = Q.recorded_gate_environment("display", environment, actual)
        self.assertEqual(controlled["HOME"], "/home/alex")
        self.assertEqual(controlled["CARGO_HOME"], "/home/runner/.cargo")
        self.assertEqual(controlled["RUSTUP_HOME"], "/home/runner/.rustup")
        self.assertEqual({key: controlled[key] for key in actual}, actual)
        self.assertEqual(environment, {"HOME": "/home/runner", "PATH": "/bin", "GOCACHE": "/old"})

    def test_recorded_home_keeps_explicit_rust_locations_and_other_units(self):
        environment = {"HOME": "/home/runner", "CARGO_HOME": "/tools/cargo",
                       "RUSTUP_HOME": "/tools/rustup"}
        actual = dict.fromkeys(("GOCACHE", "GOMODCACHE", "GOPATH"), "/cache/go")
        controlled = Q.recorded_gate_environment("display", environment, actual)
        self.assertEqual(controlled["CARGO_HOME"], "/tools/cargo")
        self.assertEqual(controlled["RUSTUP_HOME"], "/tools/rustup")
        self.assertEqual(Q.recorded_gate_environment("history", environment, {}), environment)
        with self.assertRaisesRegex(ValueError, "missing actual Go cache location"):
            Q.recorded_gate_environment("display", environment, {})

    def test_function_report_preserves_raw_symbols_and_missed_counts(self):
        path = Path("/tmp/source.rs")
        report = (f"File '{path}':\nName Regions Miss Cover Lines Miss Cover\n-------\n"
                  "_Rnative 10 2 80.00% 12 3 75.00%\nTOTAL 10 2 80.00% 12 3 75.00%\n")
        self.assertEqual(Q.function_report(report), {(path, "_Rnative"): {"count": 12, "covered": 9}})

    def test_unknown_or_truncated_report_does_not_pass(self):
        with self.assertRaisesRegex(ValueError, "unexpected LLVM function report"):
            Q.function_report("LLVM format changed\n")
        with self.assertRaisesRegex(ValueError, "duplicate LLVM function"):
            Q.function_report("File '/tmp/source.rs':\nf 1 0 100% 1 0 100%\nf 1 0 100% 1 0 100%\n")

    def test_cargo_reports_actual_shared_target_and_ignores_other_packages(self):
        manifest = Path("/tmp/workspace/crate/Cargo.toml")
        row = {"reason": "compiler-artifact", "manifest_path": str(manifest),
               "executable": "/tmp/shared-cache/custom-helper", "target": {"name": "helper"}}
        other = dict(row, manifest_path="/tmp/other/Cargo.toml", executable="/tmp/wrong-helper")
        output = "build chatter\n" + json.dumps(row) + "\n" + json.dumps(other) + "\n"
        self.assertEqual(Q.artifacts(output.encode(), manifest),
                         {"helper": Path("/tmp/shared-cache/custom-helper")})

    def test_shared_library_maps_are_exported_alongside_executables(self):
        manifest = Path("/tmp/workspace/crate/Cargo.toml")
        row = {"reason": "compiler-artifact", "manifest_path": str(manifest),
               "executable": None, "target": {"name": "crate"},
               "filenames": ["/tmp/shared/libcrate.so", "/tmp/shared/libcrate.rlib"]}
        self.assertEqual(Q.artifacts(json.dumps(row).encode(), manifest),
                         {"library-libcrate.so": Path("/tmp/shared/libcrate.so")})

    def test_rust_test_scope_handles_nested_braces_comments_and_strings(self):
        source = ('fn native() {}\n#[cfg(all(test, unix))]\nmod tests {\n'
                  '/* nested { /* } */ */ fn check() { let a = r###"}"###; }\n}\n'
                  'fn production_after_tests() {}\n')
        self.assertEqual(Q.test_lines(source), {2, 3, 4, 5})

    def test_unclassified_tests_and_unclosed_modules_fail(self):
        with self.assertRaisesRegex(ValueError, "unclassified inline test"):
            Q.test_lines("#[test] fn hidden() {}\n")
        with self.assertRaisesRegex(ValueError, "unterminated test module"):
            Q.test_lines("#[cfg(test)] mod tests {\n")

    def test_windows_only_inline_test_has_explicit_exclusion(self):
        source = "#[cfg(all(test, windows))]\n#[test]\nfn windows_test() {\n}\nfn native() {}\n"
        self.assertEqual(Q.test_lines(source), {1, 2, 3, 4})


@unittest.skipUnless(os.name == "posix", "Linux process-exit controller")
class ProfileShutdownTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.run = Q.native_module().Run(argparse.Namespace(evidence=self.root))

    def command(self, source, *arguments):
        return [sys.executable, "-u", "-c", source, *map(str, arguments)]

    def test_reply_before_exit_write_reproduces_old_race_and_barrier_finishes(self):
        source = ("from pathlib import Path; import sys,time; p=Path(sys.argv[1]); "
                  "p.write_bytes(b'header'); print('ready',flush=True); "
                  "sys.stdin.buffer.read(); time.sleep(.05); "
                  "p.open('ab').write(b'complete-exit-profile')")
        old = self.root / "interrupted.profraw"
        with self.run.child(self.command(source, old)) as child:
            self.assertEqual(child.stdout.readline(), b"ready\n")
        self.assertEqual(child.returncode, -signal.SIGTERM)
        self.assertEqual(old.read_bytes(), b"header")

        complete = self.root / "complete.profraw"
        original = self.run.child
        with Q.coverage_exit_barrier(self.run):
            with self.run.child(self.command(source, complete)) as child:
                self.assertEqual(child.stdout.readline(), b"ready\n")
        self.assertEqual(child.returncode, 0)
        self.assertEqual(complete.read_bytes(), b"headercomplete-exit-profile")
        self.assertEqual(self.run.child, original)
        exits = json.loads((self.root / "coverage-consumer-exits.json").read_text())
        self.assertEqual(exits, [{"pid": child.pid, "argv": child.args, "exit": 0}])

    def test_nonzero_exit_fails_instead_of_accepting_final_reply(self):
        source = "import sys; print('ready',flush=True); sys.stdin.read(); sys.exit(7)"
        with self.assertRaisesRegex(RuntimeError, "coverage consumer exited with status 7"):
            with Q.coverage_exit_barrier(self.run):
                with self.run.child(self.command(source)) as child:
                    self.assertEqual(child.stdout.readline(), b"ready\n")
        self.assertEqual(child.returncode, 7)
        self.assertTrue(child.stdin.closed and child.stdout.closed and child.stderr.closed)

    def test_exit_timeout_fails_and_existing_cleanup_kills_and_reaps(self):
        source = ("import signal,sys,time; signal.signal(signal.SIGTERM,signal.SIG_IGN); "
                  "print('ready',flush=True); sys.stdin.read(); time.sleep(30)")
        original = self.run.child
        with self.assertRaisesRegex(RuntimeError, "coverage consumer did not exit after EOF"):
            with Q.coverage_exit_barrier(self.run, timeout=.05):
                with self.run.child(self.command(source)) as child:
                    self.assertEqual(child.stdout.readline(), b"ready\n")
        self.assertEqual(child.returncode, -signal.SIGKILL)
        self.assertTrue(child.stdin.closed and child.stdout.closed and child.stderr.closed)
        self.assertEqual(self.run.child, original)
        exits = json.loads((self.root / "coverage-consumer-exits.json").read_text())
        self.assertEqual(exits[0]["exit"], -signal.SIGKILL)

    def test_contract_error_keeps_original_error_and_reaps_child(self):
        source = "import sys; print('ready',flush=True); sys.stdin.read()"
        original = self.run.child
        with self.assertRaisesRegex(ValueError, "contract failed"):
            with Q.coverage_exit_barrier(self.run):
                with self.run.child(self.command(source)) as child:
                    self.assertEqual(child.stdout.readline(), b"ready\n")
                    raise ValueError("contract failed")
        self.assertIsNotNone(child.returncode)
        self.assertTrue(child.stdin.closed and child.stdout.closed and child.stderr.closed)
        self.assertEqual(self.run.child, original)

    def test_already_completed_communicate_keeps_closed_stdin_valid(self):
        with Q.coverage_exit_barrier(self.run):
            with self.run.child(self.command("print('complete')")) as child:
                self.assertEqual(child.communicate(timeout=5), (b"complete\n", b""))
        self.assertEqual(child.returncode, 0)


class ProfileRetentionTests(unittest.TestCase):
    def test_failure_retains_every_raw_profile_without_filtering_empty_or_corrupt(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            state = root / "evidence"
            state.mkdir()
            profiles = {"empty.profraw": b"", "corrupt.profraw": b"partial-header",
                        "normal.profraw": b"whole-profile"}
            with self.assertRaisesRegex(RuntimeError, "merge rejected profile"):
                with Q.coverage_profile_directory(state, root) as scratch:
                    for name, data in profiles.items():
                        (scratch / name).write_bytes(data)
                    paths, records = Q.profile_manifest(scratch)
                    self.assertEqual([path.name for path in paths], sorted(profiles))
                    self.assertEqual({record["name"]: record["bytes"] for record in records},
                                     {name: len(data) for name, data in profiles.items()})
                    raise RuntimeError("merge rejected profile")
            self.assertFalse(scratch.exists())
            with zipfile.ZipFile(state / "coverage-failed-profiles.zip") as archive:
                self.assertEqual(set(archive.namelist()), {*profiles, "coverage-profiles.json"})
                for name, data in profiles.items():
                    self.assertEqual(archive.read(name), data)
                self.assertEqual(json.loads(archive.read("coverage-profiles.json")), records)
            self.assertEqual(json.loads((state / "coverage-profiles.json").read_text()), records)

    def test_success_removes_owned_scratch_without_failure_archive(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with Q.coverage_profile_directory(root, root) as scratch:
                (scratch / "valid.profraw").write_bytes(b"profile")
            self.assertFalse(scratch.exists())
            self.assertEqual(list(root.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
