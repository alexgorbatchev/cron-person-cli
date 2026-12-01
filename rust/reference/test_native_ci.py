"""Hermetic failure-path tests for the migration CI controller."""
import argparse
import importlib.util
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location("native_ci", Path(__file__).with_name("native-ci.py"))
native_ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native_ci)


class ControllerTests(unittest.TestCase):
    def test_copied_crate_path_fixtures_preserve_canonical_bytes(self):
        root = native_ci.ROOT
        canonical = (root / "rust/reference/path-fixture.rs").read_bytes()
        files = {"cronrc": "native.rs", "config": "config.rs", "store": "decoding_and_io.rs",
                 "runner": "native.rs", "hook-export": "contracts.rs"}
        for unit, filename in files.items():
            with self.subTest(unit=unit):
                tests = root / f"rust/{unit}-rs/tests"
                self.assertEqual((tests / "support/path_fixture.rs").read_bytes(), canonical)
                self.assertIn('#[path = "support/path_fixture.rs"]', (tests / filename).read_text())
                self.assertNotIn('../../reference/path-fixture.rs', (tests / filename).read_text())

    def test_copied_crate_probes_preserve_the_canonical_transport(self):
        root = native_ci.ROOT
        canonical = (root / "rust/reference/native-ci/transport.rs").read_text()
        begin = "// Shared migration transport: rust/reference/native-ci/transport.rs\n"
        end = "// End shared migration transport.\n"
        for unit in ("display", "hook", "cronrc", "config", "store", "hook-export", "crontab-sync"):
            with self.subTest(unit=unit):
                text = (root / f"rust/{unit}-rs/examples/native_ci.rs").read_text()
                self.assertEqual(text.count(begin), 1)
                self.assertEqual(text.count(end), 1)
                self.assertEqual(text.split(begin, 1)[1].split(end, 1)[0], canonical)
                self.assertNotIn('include!("../../reference/', text)

    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix="native-ci-controller-")
        self.addCleanup(self.scratch.cleanup)
        self.runner = native_ci.Run(argparse.Namespace(evidence=Path(self.scratch.name),
            target="x86_64-unknown-linux-gnu", goos="linux", goarch="amd64", runner_arch="X64"))

    def test_fresh_observations_detect_a_changed_candidate(self):
        cases = [{"fn": "Text", "args": ["remove", "", ""]}]
        with patch.object(self.runner, "command", side_effect=[b'{"ok":"original"}\n', b'{"ok":"changed"}\n']):
            with self.assertRaisesRegex(RuntimeError, "1/1 mismatches"):
                self.runner.compare("changed", cases, ["fixture"])
        self.assertEqual(json.loads((self.runner.state / "changed.json").read_text())["mismatches"], 1)

    def test_windows_preserves_writable_os_temp_but_removes_cross_build_overrides(self):
        with patch.dict(native_ci.os.environ, TEMP="native-temp", TMP="native-temp", GOOS="other", GOTMPDIR="build-only"), \
             patch.object(native_ci.os, "name", "nt"):
            # Keep the real host's path class while testing environment selection.
            with patch.object(native_ci, "Path", type(self.runner.state)):
                runner = native_ci.Run(self.runner.args)
        self.assertEqual(runner.env["TEMP"], "native-temp")
        self.assertEqual(runner.env["TMP"], "native-temp")
        self.assertNotIn("GOTMPDIR", runner.env)
        self.assertNotIn("GOOS", runner.env)

    def test_missing_reply_fails_instead_of_truncating_zip(self):
        with patch.object(self.runner, "command", side_effect=[b'{"ok":""}\n', b'']):
            with self.assertRaisesRegex(RuntimeError, "reply count mismatch"):
                self.runner.compare("missing", [{"fn": "Text", "args": []}], ["fixture"])

    def test_matching_native_results_pass(self):
        with patch.object(self.runner, "command", return_value=b'{"error":"native OS diagnostic"}\n'):
            self.runner.compare("matching", [{"fn": "Scenario", "args": ["missing-parent"]}], ["fixture"])
        self.assertEqual(json.loads((self.runner.state / "matching.json").read_text())["mismatches"], 0)

    def test_store_process_reports_and_fault_traces_belong_to_uploaded_evidence(self):
        with patch.object(self.runner, "command", return_value=b"") as command:
            self.runner.tests("store", "plain")
        call = next(item for item in command.call_args_list if item.args[0] == "store-plain-native")
        self.assertEqual(call.kwargs["env"]["CRON_PERSON_STORE_NATIVE_REPORT"],
                         str(self.runner.state / "store-plain-native-process.json"))
        self.assertEqual(call.kwargs["env"]["PATH"], self.runner.env["PATH"])

    def test_macos_sync_replays_every_original_input_against_fresh_native_go(self):
        self.runner.args.goos = "darwin"
        cases = native_ci.records((native_ci.ROOT / "rust/crontab-sync-rs/cases.jsonl").read_bytes())
        replies = b"".join((json.dumps({"ok": "actual-native-" + str(i)}) + "\n").encode()
                           for i in range(len(cases)))
        self.runner.binary("reference").write_bytes(b"unexecuted fixture executable")
        with patch.object(self.runner, "command", return_value=replies) as command:
            self.runner.tests("crontab-sync", "plain")
        original = next(call for call in command.call_args_list if call.args[0].endswith("fresh-go"))
        requests = native_ci.records(original.args[2])
        self.assertEqual(requests, [{"unit": "crontab-sync", "fn": case["fn"], "args": case["args"]}
                                    for case in cases])
        replay = next(call for call in command.call_args_list if call.args[0].endswith("-replay"))
        observed = native_ci.records(Path(replay.kwargs["env"]["CRON_PERSON_SYNC_GO_CASES"]).read_bytes())
        self.assertEqual(len(observed), len(cases))
        self.assertEqual(observed[-1], {"fn": cases[-1]["fn"], "args": cases[-1]["args"],
                                       "ok": "actual-native-" + str(len(cases) - 1)})

    def test_macos_sync_rejects_missing_or_malformed_original_replies(self):
        self.runner.args.goos = "darwin"
        count = len(native_ci.records((native_ci.ROOT / "rust/crontab-sync-rs/cases.jsonl").read_bytes()))
        self.runner.binary("reference").write_bytes(b"unexecuted fixture executable")
        for reply in (b"", b'{"ok":"","panic":"changed"}\n' * count):
            with self.subTest(reply=reply[:40]), \
                    patch.object(self.runner, "command", return_value=reply):
                with self.assertRaisesRegex(RuntimeError, "reply count or shape"):
                    self.runner.tests("crontab-sync", "plain")

    def test_original_reference_build_uses_owned_scratch_and_captured_environment(self):
        self.runner.env['GOROOT'] = 'captured-root'
        with patch.object(self.runner, "command", return_value=b"") as command:
            self.runner.prepare_reference()
        command.assert_called_once()
        call = command.call_args
        self.assertEqual(call.args[0], 'prepare-reference')
        self.assertEqual(call.args[1][:4], ['go', 'build', '-o', self.runner.binary('reference')])
        self.assertEqual(call.kwargs['env']['GOROOT'], 'captured-root')
        self.assertFalse(Path(call.kwargs['env']['GOTMPDIR']).exists())

    def test_windows_store_fixture_regressions_require_three_actual_passes(self):
        for mode in ("default", "plain"):
            with self.subTest(mode=mode), patch.object(native_ci.os, "name", "nt"), \
                    patch.object(self.runner, "command", return_value=(
                        b"test result: ok. 3 passed; 0 failed; 0 ignored;\n")) as command:
                self.runner.tests("store", mode)
            selected = [call for call in command.call_args_list
                        if call.args[0].endswith("windows_fixture_modes")]
            self.assertEqual(len(selected), 1)
        for output in (b"", b"test result: ok. 0 passed; 0 failed; 3 ignored;\n",
                       b"test result: ok. 2 passed; 0 failed; 0 ignored;\n"):
            with self.subTest(output=output), patch.object(native_ci.os, "name", "nt"), \
                    patch.object(self.runner, "command", return_value=output):
                with self.assertRaisesRegex(RuntimeError, "three executed passes"):
                    self.runner.tests("store", "default")

    def test_windows_crontab_contracts_keep_argv_and_stdin_observations(self):
        self.runner.binary("reference").write_bytes(b"unexecuted fixture executable")
        for changed in (False, True):
            fixture_roots = set()
            def execute(name, argv, data, env):
                case = native_ci.records(data)[0]
                self.assertEqual(case["fn"], "NativeSystem")
                self.assertEqual(bytes.fromhex(case["args"][2]), b"in\0p\xffut\r\n")
                self.assertNotIn("NATIVE_CI_TOOL", env)
                directory = Path(case["args"][1])
                fixture_roots.add(directory.parent)
                files = list(directory.iterdir())
                self.assertEqual(len(files), 1)
                self.assertIn(files[0].suffix, (".exe", ".bat", ".cmd"))
                # The reply alone cannot establish parity: child-observed argv matters.
                Path(env["NATIVE_CI_ARGV_FILE"]).write_bytes(
                    b'["changed"]' if changed and name.endswith("-rust") else b'["crontab"]')
                Path(env["NATIVE_CI_STDIN_FILE"]).write_bytes(bytes.fromhex(case["args"][2]))
                return b'{"ok":"same product outcome"}\n'
            with self.subTest(changed_argv=changed), patch.object(self.runner, "command", side_effect=execute):
                if changed:
                    with self.assertRaisesRegex(RuntimeError, "10/10 native process mismatches"):
                        self.runner.crontab_windows_contracts("plain")
                else:
                    self.runner.crontab_windows_contracts("plain")
            report = json.loads((self.runner.state / "crontab-plain-windows-process.json").read_text())
            self.assertEqual(report["cases"], 10)
            self.assertEqual(report["mismatches"], 10 if changed else 0)
            self.assertTrue(all(not root.exists() for root in fixture_roots))

    def test_emulated_rust_host_is_rejected(self):
        with patch.object(self.runner, "command", side_effect=[b'host: aarch64-unknown-linux-gnu\n', b'linux\namd64\nlinux\namd64\n']), \
             patch.object(native_ci.platform, "machine", return_value="x86_64"):
            with self.assertRaisesRegex(RuntimeError, "host mismatch"):
                self.runner.identity()

    def test_cross_go_build_is_rejected(self):
        with patch.object(self.runner, "command", side_effect=[b'host: x86_64-unknown-linux-gnu\n', b'linux\namd64\nlinux\narm64\n']), \
             patch.object(native_ci.platform, "machine", return_value="x86_64"):
            with self.assertRaisesRegex(RuntimeError, "Go is not native"):
                self.runner.identity()

    def test_process_failure_preserves_diagnostic(self):
        with self.assertRaisesRegex(RuntimeError, "fixture diagnostic"):
            self.runner.command("failed", [sys.executable, "-c", "import sys; sys.stderr.write('fixture diagnostic'); sys.exit(23)"])
        self.assertIn(b"fixture diagnostic", (self.runner.state / "failed.log").read_bytes())

    def test_unicode_pipe_ignores_inherited_python_encoding(self):
        with patch.dict(native_ci.os.environ, PYTHONIOENCODING="ascii", PYTHONUTF8="0"):
            runner = native_ci.Run(self.runner.args)
        observed = runner.command("unicode", [sys.executable, "-c", "print(chr(0x96ea))"])
        self.assertEqual(observed.decode("utf-8").strip(), "雪")

    def test_hung_process_is_killed_reaped_and_partial_output_retained(self):
        children = []
        original = subprocess.Popen
        def spawn(*args, **kwargs):
            child = original(*args, **kwargs)
            children.append(child)
            return child
        with patch.object(native_ci.subprocess, "Popen", side_effect=spawn):
            with self.assertRaises(subprocess.TimeoutExpired):
                self.runner.command("timeout", [sys.executable, "-c",
                    "import sys,time; print('partial stdout',flush=True); "
                    "print('partial stderr',file=sys.stderr,flush=True); time.sleep(30)"], timeout=1)
        self.assertIsNotNone(children[0].poll())
        output = (self.runner.state / "timeout.log").read_bytes()
        self.assertIn(b"partial stdout", output)
        self.assertIn(b"partial stderr", output)
        record = json.loads((self.runner.state / "commands.jsonl").read_text())
        self.assertEqual(record["timeout_seconds"], 1)
        self.assertEqual(record["exit"], children[0].returncode)

    def test_timeout_without_exception_output_drains_after_cleanup(self):
        expired = subprocess.TimeoutExpired(["fixture"], 1)
        child = Mock(returncode=-9)
        events = []
        def communicate(*args, **kwargs):
            events.append("communicate")
            if len(events) == 1:
                raise expired
            return b"complete stdout", b"complete stderr"
        child.communicate.side_effect = communicate
        with patch.object(native_ci.subprocess, "Popen", return_value=child), \
                patch.object(self.runner, "stop", side_effect=lambda _: events.append("stop")):
            with self.assertRaises(subprocess.TimeoutExpired) as caught:
                self.runner.command("windows-timeout", ["fixture"], timeout=1)
        self.assertIs(caught.exception, expired)
        self.assertEqual(events, ["communicate", "stop", "communicate"])
        self.assertEqual(child.communicate.call_args.kwargs, {"timeout": 5})
        self.assertEqual((self.runner.state / "windows-timeout.log").read_bytes(),
                         b"complete stdout\n--- stderr ---\ncomplete stderr")

    @unittest.skipIf(os.name == "nt", "POSIX process groups")
    def test_zombie_group_permission_error_reaps_leader_then_retries(self):
        child = Mock(pid=123)
        with patch.object(native_ci.os, "killpg", side_effect=[PermissionError(), ProcessLookupError(), ProcessLookupError()]) as kill:
            self.runner.stop(child)
        child.poll.assert_called_once()
        self.assertEqual(kill.call_count, 3)
        self.assertEqual(child.wait.call_args_list[0].kwargs, {"timeout": 0.02})
        self.assertEqual(child.wait.call_args_list[-1].kwargs, {"timeout": 2})

    @unittest.skipIf(os.name == "nt", "POSIX process groups")
    def test_permission_error_during_exit_waits_before_retry(self):
        child = Mock(pid=123)
        child.wait.side_effect = [subprocess.TimeoutExpired("fixture", .02), 0, 0]
        with patch.object(native_ci.os, "killpg", side_effect=[PermissionError(), PermissionError(), ProcessLookupError(), ProcessLookupError()]) as kill:
            self.runner.stop(child)
        self.assertEqual(kill.call_count, 4)
        self.assertEqual(child.wait.call_count, 3)

    @unittest.skipIf(os.name == "nt", "POSIX process groups")
    def test_inaccessible_live_group_is_not_reported_as_cleaned(self):
        child = Mock(pid=123)
        with patch.object(native_ci.os, "killpg", side_effect=PermissionError("group still inaccessible")), \
             patch.object(native_ci.time, "monotonic", side_effect=[0, 3]):
            with self.assertRaisesRegex(PermissionError, "still inaccessible"):
                self.runner.stop(child)

    def test_jsonl_keeps_unicode_separators_inside_values(self):
        value = {"ok": "a\u0085b\u2028c\u2029d"}
        data = (json.dumps(value, ensure_ascii=False) + "\n").encode()
        self.assertEqual(native_ci.records(data), [value])
        with patch.object(self.runner, "command", return_value=data):
            self.runner.compare("unicode-record", [{"fn": "DecodeRun", "args": []}], ["fixture"])

    def test_original_inputs_are_retained_with_unit_routing(self):
        for unit in native_ci.ADDED:
            original = native_ci.records((native_ci.ROOT / f"rust/{unit}-rs/cases.jsonl").read_bytes())
            cases = self.runner.cases(unit)
            self.assertEqual(cases, [{"unit": unit, "fn": item["fn"], "args": item["args"]} for item in original])

    def test_exact_approved_difference_keeps_fresh_go_observation(self):
        approval = native_ci.records((native_ci.ROOT / "rust/cronrc-rs/known-diffs.jsonl").read_bytes())[0]
        case = {"unit": "cronrc", "fn": approval["fn"], "args": approval["args"]}
        original = {"panic": "fresh native panic"}
        with patch.object(self.runner, "command", side_effect=[json.dumps(original).encode(), json.dumps(approval["actual"]).encode()]):
            self.runner.compare("approved", [case], ["fixture"], "cronrc")
        report = json.loads((self.runner.state / "approved.json").read_text())
        self.assertEqual((report["exact"], report["approved_differences"], report["mismatches"]), (0, 1, 0))
        self.assertEqual(report["accepted"][0]["go"], original)

    def test_approval_never_waives_changed_candidate_or_other_arguments(self):
        approval = native_ci.records((native_ci.ROOT / "rust/cronrc-rs/known-diffs.jsonl").read_bytes())[0]
        for arguments, actual in ((approval["args"], {"error": "new unapproved diagnostic"}),
                                  (["different input"], approval["actual"])):
            with self.subTest(arguments=arguments, actual=actual):
                with patch.object(self.runner, "command", side_effect=[b'{"ok":"original"}', json.dumps(actual).encode()]):
                    with self.assertRaisesRegex(RuntimeError, "1/1 mismatches"):
                        self.runner.compare("unapproved", [{"fn": approval["fn"], "args": arguments}], ["fixture"], "cronrc")

    def test_exact_matching_go_is_not_counted_as_an_exception(self):
        approval = native_ci.records((native_ci.ROOT / "rust/cronrc-rs/known-diffs.jsonl").read_bytes())[0]
        with patch.object(self.runner, "command", return_value=json.dumps(approval["actual"]).encode()):
            self.runner.compare("exact", [approval], ["fixture"], "cronrc")
        report = json.loads((self.runner.state / "exact.json").read_text())
        self.assertEqual((report["exact"], report["approved_differences"]), (1, 0))

    def test_native_approval_is_scoped_to_platform_unit_input_and_observation(self):
        approvals = native_ci.records((native_ci.ROOT / "rust/reference/native-ci-known-diffs.jsonl").read_bytes())
        for approval in approvals:
            case = {key: approval[key] for key in ("unit", "fn", "args")}
            for changed in (None, "goos", "unit", "fn", "args", "actual"):
                with self.subTest(approval=case, changed=changed):
                    self.runner.args.goos = approval["goos"] if changed != "goos" else "linux"
                    unit = approval["unit"] if changed != "unit" else "unrelated-unit"
                    candidate = dict(case)
                    if changed == "fn":
                        candidate["fn"] = "Other"
                    if changed == "args":
                        candidate["args"] = ["other input"]
                    actual = approval["actual"] if changed != "actual" else {"error": "other diagnostic"}
                    with patch.object(self.runner, "command", side_effect=[b'{"ok":"fresh native Go"}', json.dumps(actual).encode()]):
                        if changed is None:
                            self.runner.compare("native-approved", [candidate], ["fixture"], unit)
                            report = json.loads((self.runner.state / "native-approved.json").read_text())
                            self.assertEqual(report["accepted"][0]["go"], {"ok": "fresh native Go"})
                            self.assertEqual(report["approved_differences"], 1)
                        else:
                            with self.assertRaisesRegex(RuntimeError, "1/1 mismatches"):
                                self.runner.compare("native-unapproved", [candidate], ["fixture"], unit)

    def test_interactive_child_is_reaped_after_failed_assertion(self):
        with self.assertRaisesRegex(AssertionError, "contract failed"):
            with self.runner.child([sys.executable, "-c", "print('{}', flush=True); import time; time.sleep(30)"]) as child:
                self.assertEqual(self.runner.reply(child), {})
                raise AssertionError("contract failed")
        self.assertIsNotNone(child.poll())
        self.assertTrue(all(stream.closed for stream in (child.stdin, child.stdout, child.stderr)))

    def test_interactive_reply_timeout_stops_holder(self):
        with self.runner.child([sys.executable, "-c", "import time; time.sleep(30)"]) as child:
            with self.assertRaisesRegex(TimeoutError, "reply timed out"):
                self.runner.reply(child, timeout=0.03)
            self.assertIsNotNone(child.poll())

    def test_interactive_eof_is_a_failure(self):
        with self.runner.child([sys.executable, "-c", "pass"]) as child:
            with self.assertRaisesRegex(RuntimeError, "without a reply"):
                self.runner.reply(child)

    def test_directory_fixture_is_removed_on_comparison_failure(self):
        cases = []
        def fail(name, inputs, candidate):
            cases.extend(inputs)
            raise RuntimeError("candidate changed")
        with patch.object(self.runner, "compare", side_effect=fail):
            with self.assertRaisesRegex(RuntimeError, "candidate changed"):
                self.runner.directory_contracts("hook-export", "plain")
        self.assertFalse(Path(cases[0]["args"][0]).parent.exists())

    def test_hyphenated_unit_uses_native_library_stem_and_direct_api(self):
        with patch.object(self.runner, "command"), patch.object(self.runner, "compare") as compare, \
             patch.object(native_ci, "feature_modes", return_value=("default", "plain")), \
             patch.object(self.runner, "directory_contracts") as direct:
            self.runner.contracts("hook-export", "default")
        self.assertIn("hook_export_rs", str(compare.call_args.args[2][-1]))
        direct.assert_called_once_with("hook-export", "default")

    def test_plain_routes_execute_actual_native_consumers(self):
        for unit, method in (("history", "history_contracts"), ("runner", "runner_contracts")):
            with self.subTest(unit=unit), patch.object(self.runner, "command"), patch.object(self.runner, method) as direct:
                self.runner.contracts(unit, "plain")
                direct.assert_called_once_with("plain")

    def test_history_root_comparison_preserves_native_classification_and_fixtures(self):
        for goos, fault in (("windows", None), ("linux", None),
                            ("windows", "candidate"), ("windows", "mutation"),
                            ("windows", "original")):
            roots = set()
            self.runner.args.goos = goos

            def execute(name, argv, timeout):
                self.assertEqual(timeout, 15)
                _, operation, path, *args = argv
                path = Path(path)
                roots.add(path.parent)
                self.assertEqual(args, [] if operation == "list" else
                                 ["20200101T000000.000000Z-missing"])
                if path.name == "root-as-file":
                    self.assertTrue(path.is_file())
                else:
                    self.assertFalse(path.exists())
                missing = path.name == "absent" or goos == "windows"
                if missing and operation == "list":
                    reply = []
                else:
                    message = ("run not found: " + args[0] if missing else
                               f"reading history: open {path}: not a directory")
                    reply = {"error": message, "not_found": missing,
                             "error_b64": native_ci.base64.b64encode(message.encode()).decode()}
                if fault == "candidate" and name.endswith("-rust") and operation == "list":
                    reply = {"error": "candidate incorrectly reports an error"}
                if fault == "original" and operation == "list":
                    reply = {"error": "both endpoints have the wrong classification"}
                if fault == "mutation" and name.endswith("-rust") and path.is_file():
                    path.write_bytes(b"modified by consumer")
                return json.dumps(reply).encode()

            with self.subTest(goos=goos, fault=fault), \
                    patch.object(self.runner, "command", side_effect=execute) as command:
                if fault:
                    with self.assertRaisesRegex(RuntimeError, "root contract failures"):
                        self.runner.history_root_contracts("test", {"go": "go", "rust": "rust"})
                else:
                    self.assertEqual(self.runner.history_root_contracts(
                        "test", {"go": "go", "rust": "rust"}), 4)
            report = json.loads((self.runner.state / "history-test-roots.json").read_text())
            self.assertEqual(report["cases"], 4)
            self.assertEqual(command.call_count, 8)
            self.assertEqual(bool(report["mismatches"]), bool(fault))
            self.assertEqual(len(report["observations"]), 4)
            self.assertTrue(all(set(item["replies"]) == {"go", "rust"}
                                for item in report["observations"]))
            self.assertTrue(all(not root.exists() for root in roots))

    def test_failed_bridge_does_not_hide_independent_native_process_route(self):
        with patch.object(self.runner, "command"), patch.object(self.runner, "compare", side_effect=RuntimeError("bridge defect")), \
             patch.object(native_ci, "feature_modes", return_value=("default", "plain")), \
             patch.object(self.runner, "runner_contracts") as direct:
            with self.assertRaisesRegex(RuntimeError, "bridge defect"):
                self.runner.contracts("runner", "default")
            direct.assert_called_once_with("default")
        report = json.loads((self.runner.state / "runner-default-routes.json").read_text())
        self.assertEqual(report["failures"][0]["route"], "bridge")


class FreshTransportTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        evidence = os.environ.get("NATIVE_CI_EVIDENCE")
        cls.reference = Path(evidence) / ("reference" + native_ci.SUFFIX) if evidence else None
        if cls.reference is None or not cls.reference.is_file():
            raise unittest.SkipTest("fresh native Go fixture requires controller prepare")

    def call(self, cases):
        result = subprocess.run([str(self.reference.resolve())], input="".join(json.dumps(c) + "\n" for c in cases).encode(),
                                capture_output=True, timeout=20, check=True)
        return native_ci.records(result.stdout)

    def test_all_seven_units_call_genuine_reference_adapters(self):
        cases = [
            {"unit": "cronrc", "fn": "Describe", "args": ["@daily"]},
            {"unit": "config", "fn": "Defaults", "args": []},
            {"unit": "history", "fn": "TaskIDBytes", "args": ["", ""]},
            {"unit": "store", "fn": "Scenario", "args": ['{"steps":[{"op":"new"},{"op":"list"}]}']},
            {"unit": "runner", "fn": "Scenario", "args": ["{"]},
            {"unit": "hook-export", "fn": "Scenario", "args": ['{"content":"zz"}']},
            {"unit": "crontab-sync", "fn": "Scenario", "args": ["{"]},
        ]
        replies = self.call(cases)
        self.assertEqual(len(replies), len(cases))
        self.assertTrue(all(set(reply) in ({"ok"}, {"error"}) for reply in replies), replies)
        self.assertEqual(replies[2], {"ok": "6e340b9cffb3"})
        self.assertTrue(all("unknown unit/function" not in str(reply) for reply in replies))

    def test_real_description_panic_does_not_truncate_following_replies(self):
        replies = self.call([{"unit": "cronrc", "fn": "Describe", "args": ["0 9 * ? *"]},
                             {"unit": "config", "fn": "Defaults", "args": []}])
        self.assertIn("panic", replies[0])
        self.assertIn("ok", replies[1])

    def test_scenario_routing_does_not_fall_back_to_filelock(self):
        replies = self.call([{"unit": "unrecognized", "fn": "Scenario", "args": ["anything"]}])
        self.assertIn("unknown unit/function", replies[0]["error"])

    def controller(self, root):
        runner = native_ci.Run(argparse.Namespace(evidence=root / "evidence"))
        runner.output = root / "target"
        (runner.output / "examples").mkdir(parents=True)
        for name in ("reference", "history-native", "runner-native"):
            shutil.copyfile(self.reference.parent / (name + native_ci.SUFFIX), runner.binary(name))
            runner.binary(name).chmod(0o700)
        return runner

    def test_history_controller_with_real_go_locks_and_follow_on_both_endpoints(self):
        # This tests orchestration with a Go self-oracle, never Rust acceptance.
        with tempfile.TemporaryDirectory(prefix="native-ci-history-controller-") as scratch:
            runner = self.controller(Path(scratch))
            shutil.copyfile(runner.binary("history-native"), runner.output / "examples" / ("native_ci" + native_ci.SUFFIX))
            (runner.output / "examples" / ("native_ci" + native_ci.SUFFIX)).chmod(0o700)
            runner.history_contracts("controller-go-selfcheck")

    @unittest.skipIf(os.name == "nt", "Python exec shim self-check uses a Unix shebang; actual native runner contracts remain enabled")
    def test_runner_controller_with_real_go_process_tree_on_both_endpoints(self):
        with tempfile.TemporaryDirectory(prefix="native-ci-runner-controller-") as scratch:
            runner = self.controller(Path(scratch))
            shim = runner.output / "examples" / "native_ci"
            shim.write_text(f"#!{sys.executable}\nimport os,sys\nos.execv({str(runner.binary('runner-native'))!r}, [{str(runner.binary('runner-native'))!r}, *sys.argv[1:3], sys.argv[3] + 'ms'])\n", encoding="utf-8")
            shim.chmod(0o700)
            runner.runner_contracts("controller-go-selfcheck")


if __name__ == "__main__":
    unittest.main()
