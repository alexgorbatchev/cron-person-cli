"""Failure-path contracts for complete, exact managed-reference observations."""
import importlib.util
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

SPEC = importlib.util.spec_from_file_location("managed_dashboard", Path(__file__).with_name("managed-dashboard-qualification.py"))
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class ObservationTests(unittest.TestCase):
    def test_packaged_patch_and_controller_pin_agree(self):
        patch = MODULE.ROOT / "rust/tooling/managed-reference.patch"
        manifest = json.loads(patch.with_name("managed-reference-manifest.json").read_text())
        self.assertEqual(MODULE.BASE.digest(patch), MODULE.MANAGED_PATCH_SHA256)
        self.assertEqual(manifest["patchSha256"], MODULE.MANAGED_PATCH_SHA256)

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.path = Path(self.temporary.name) / "replies.jsonl"
        self.supplied = [{"fn": "Scenario", "args": [value]} for value in ("first", "second")]

    def write(self, rows):
        self.path.write_text("".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows))

    def rows(self):
        return [dict(value, ok="response") for value in self.supplied]

    def test_complete_actual_input_inventory(self):
        self.assertEqual(len(MODULE.inputs()), 140)

    def test_unicode_separators_stay_in_one_reply(self):
        rows = self.rows()
        rows[0]["ok"] = "a\u2028b\u2029c"
        self.write(rows)
        self.assertEqual(MODULE.observations(self.path, self.supplied), rows)

    def test_missing_duplicate_and_reordered_replies_fail(self):
        rows = self.rows()
        for candidate in (rows[:1], rows + rows[:1], [rows[0], rows[0]], rows[::-1]):
            with self.subTest(candidate=candidate):
                self.write(candidate)
                with self.assertRaises(ValueError):
                    MODULE.observations(self.path, self.supplied)

    def test_panics_missing_results_and_multiple_outcomes_fail(self):
        for value in ({"panic": "failed"}, {}, {"ok": "x", "error": "y"}, {"ok": None}, {"missing": "Scenario"}):
            with self.subTest(value=value):
                rows = self.rows()
                rows[0] = dict(self.supplied[0], **value)
                self.write(rows)
                with self.assertRaises(ValueError):
                    MODULE.observations(self.path, self.supplied)

    def test_error_and_response_bytes_are_not_normalized(self):
        first, second = self.rows(), self.rows()
        second[0]["ok"] = "Response"
        with self.assertRaises(ValueError):
            MODULE.equal_observations(first, second)
        second[0] = dict(self.supplied[0], error="response")
        with self.assertRaises(ValueError):
            MODULE.equal_observations(first, second)


class FailedRecordingTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        root = Path(self.temporary.name)
        self.stage, self.evidence = root / "stage", root / "evidence"
        self.stage.mkdir()
        self.evidence.mkdir()
        self.qualification = object.__new__(MODULE.Qualification)
        self.qualification.tool = root / "unused-tool"
        self.qualification.run = SimpleNamespace(state=self.evidence, command=Mock())

    def test_timeout_retains_partial_cases_receipt_and_streams_before_stage_cleanup(self):
        partial = b'{"fn":"Scenario","args":["first"],"ok":"partial"}\n'
        receipt = b'{"partial":true}\n'
        error = subprocess.TimeoutExpired(["unused-tool"], 1, output=b"partial stdout\xff", stderr=b"partial stderr")

        def timeout(*_args, **_kwargs):
            (self.stage / "cases.jsonl").write_bytes(partial)
            (self.stage / "recorded-from.json").write_bytes(receipt)
            raise error

        self.qualification.run.command.side_effect = timeout
        with self.assertRaises(subprocess.TimeoutExpired) as raised:
            self.qualification.record(self.stage, "record-one", [])
        self.assertIs(raised.exception, error)
        for path in self.stage.iterdir():
            path.unlink()
        self.stage.rmdir()
        self.assertEqual((self.evidence / "record-one-cases.jsonl").read_bytes(), partial)
        self.assertEqual((self.evidence / "record-one-recorded-from.json").read_bytes(), receipt)
        self.assertEqual((self.evidence / "record-one-timeout-stdout.log").read_bytes(), error.output)
        self.assertEqual((self.evidence / "record-one-timeout-stderr.log").read_bytes(), error.stderr)
        self.assertFalse(json.loads((self.evidence / "record-one-recording-status.json").read_text())["command_completed"])
        failure = json.loads((self.evidence / "record-one-command-failure.json").read_text())
        self.assertEqual(failure["type"], "TimeoutExpired")
        self.assertEqual(failure["timeout"], 1)

    def test_failed_command_without_recording_remains_failed_and_retains_metadata(self):
        self.qualification.run.command.side_effect = RuntimeError("record exited 1")
        with self.assertRaisesRegex(RuntimeError, "record exited 1"):
            self.qualification.record(self.stage, "record-two", [])
        status = json.loads((self.evidence / "record-two-recording-status.json").read_text())
        self.assertFalse(status["command_completed"])
        self.assertEqual(status["available_files"], [])
        self.assertFalse((self.evidence / "record-two-cases.jsonl").exists())
        failure = json.loads((self.evidence / "record-two-command-failure.json").read_text())
        self.assertEqual(failure["error"], "record exited 1")


if __name__ == "__main__":
    unittest.main()
