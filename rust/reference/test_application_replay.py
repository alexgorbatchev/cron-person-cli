"""Reject partial replays, broader waivers and runtime Go fallback receipts."""

import importlib.util
from pathlib import Path
import tempfile
import unittest


SPEC = importlib.util.spec_from_file_location("application_replay", Path(__file__).with_name("application-replay.py"))
REPLAY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REPLAY)


class ReplayAcceptanceTests(unittest.TestCase):
    def test_fresh_go_requires_every_original_case(self):
        valid = {"total": 556, "passed": 556, "skipped": 0, "failures": []}
        REPLAY.validate_result(valid, False)
        for changed in ({"total": 555}, {"passed": 555}, {"skipped": 1},
                        {"failures": [{"case": "changed-original"}]}, {"failures": None}):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                REPLAY.validate_result(valid | changed, False)

    def test_native_replay_requires_exact_approval_accounting(self):
        valid = {"total": 556, "success": True, "exact": 538, "accepted": 18,
                 "unexpected": [], "staleApprovals": [],
                 "fallback": None}
        REPLAY.validate_result(valid, True)
        for changed in ({"success": False}, {"success": "false"}, {"total": 555}, {"accepted": 17},
                        {"unexpected": ["new-difference"]}, {"staleApprovals": ["unused-waiver"]},
                        {"unexpected": None}, {"staleApprovals": None}):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                REPLAY.validate_result(valid | changed, True)

    def test_native_replay_retains_raw_absence_without_inventing_measurements(self):
        valid = {"total": 556, "success": True, "exact": 538, "accepted": 18,
                 "unexpected": [], "staleApprovals": []}
        REPLAY.validate_result(valid | {"fallback": None}, True)
        with self.assertRaises(ValueError):
            REPLAY.validate_result(valid, True)
        for fallback in ({}, {"cases": 0}, {"cases": 1, "total": 1, "rate": .001},
                         {"cases": 0, "total": 0, "rate": 0}, {"cases": 0, "total": 555, "rate": 0},
                         {"cases": 0, "total": 556, "rate": 0},
                         {"cases": 0, "total": 556, "rate": 1}):
            with self.subTest(fallback=fallback), self.assertRaises(ValueError):
                REPLAY.validate_result(valid | {"fallback": fallback}, True)

    def test_standalone_guard_rejects_real_runtime_reference_and_receipt_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            environment = REPLAY.standalone_environment({"KEEP": "value"}, root)
            self.assertEqual(environment["KEEP"], "value")
            missing = Path(environment["CRON_PERSON_GO_REFERENCE"])
            receipt = Path(environment["RUST_ANYTHING_FALLBACK_LOG"])
            self.assertFalse(missing.exists())
            self.assertFalse(receipt.exists())
            REPLAY.validate_standalone_environment(environment)
            receipt.write_bytes(b"")
            REPLAY.validate_standalone_environment(environment)
            receipt.write_bytes(b"unexpected Go dispatch\n")
            with self.assertRaisesRegex(ValueError, "fallback bytes"):
                REPLAY.validate_standalone_environment(environment)
            receipt.unlink()
            missing.write_text("occupied runtime reference")
            with self.assertRaisesRegex(ValueError, "remain absent"):
                REPLAY.validate_standalone_environment(environment)
            missing.unlink()
            receipt.mkdir()
            with self.assertRaises(IsADirectoryError):
                REPLAY.validate_standalone_environment(environment)


if __name__ == "__main__":
    unittest.main()
