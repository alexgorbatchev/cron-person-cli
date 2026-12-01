"""Offline contracts for isolated lift-gate diagnostics; no native execution."""

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock


SPEC = importlib.util.spec_from_file_location("lift_gates", Path(__file__).with_name("lift-gates.py"))
GATES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATES)


class GateDiagnosticsTests(unittest.TestCase):
    def test_selection_is_narrow_and_rejects_unknown_or_duplicate_units(self):
        self.assertEqual(GATES.select_units("history"), ("history",))
        self.assertEqual(GATES.select_units(""), GATES.DEFAULT_UNITS)
        for text in ("../app", "history,history", "history,", "history, store"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                GATES.select_units(text)

    def test_failed_gate_keeps_exact_details_and_requires_consistent_status(self):
        result = {"passed": False, "checks": [{"name": "cargo test", "passed": False,
                   "detail": "real assertion\nsecond diagnostic", "fix": "cargo test"}]}
        self.assertEqual(GATES.gate_result(json.dumps(result), 1), result)
        for value, code in ((result, 0), ({"passed": True, "checks": result["checks"]}, 0),
                            ({"passed": False, "checks": []}, 1),
                            ({"passed": False, "checks": [{"name": "test", "passed": False}]}, 1)):
            with self.subTest(value=value, code=code), self.assertRaises(ValueError):
                GATES.gate_result(json.dumps(value), code)

    def test_stage_pins_original_reference_and_keeps_runtime_helpers_outside(self):
        with tempfile.TemporaryDirectory(prefix="lift-gate-contract-") as directory:
            root = Path(directory)
            project, stage = root / "project", root / "stage"
            unit = project / "rust/history-rs"
            unit.mkdir(parents=True)
            manifest = {"schema": "rust-anything/bridge@1", "root": "../..", "unit": "rust/reference/history/"}
            (unit / "rust-anything.json").write_text(json.dumps(manifest))
            (unit / "test.rs").write_text("fn actual_fixture() {}")
            assets = ("cmd/assets/index.html", "rust/reference/fixture.txt")
            for name in assets:
                target = project / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"actual input\x00\xff")
            helper = project / "rust/reference/history-native.py"
            helper.write_text("raise RuntimeError('outside stage')")
            with mock.patch.object(GATES.APP, "closure", return_value=[unit]), mock.patch.object(GATES.APP, "SOURCE_INPUTS", assets):
                inventory = GATES.isolated_sources(project, stage)
                self.assertEqual(json.loads((stage / "rust/history-rs/rust-anything.json").read_bytes())["root"], str(project))
                self.assertEqual(json.loads((unit / "rust-anything.json").read_bytes()), manifest)
                self.assertFalse((stage / "rust/reference/history-native.py").exists())
                self.assertEqual((stage / assets[0]).read_bytes(), b"actual input\x00\xff")
                self.assertIn("test.rs", inventory["rust/history-rs"])
                with self.assertRaises(ValueError):
                    GATES.isolated_sources(project, stage)

    def test_stage_rejects_foreign_original_root(self):
        with tempfile.TemporaryDirectory(prefix="lift-gate-contract-") as directory:
            root = Path(directory)
            project = root / "project"
            unit = project / "rust/history-rs"
            unit.mkdir(parents=True)
            (unit / "rust-anything.json").write_text(json.dumps({"schema": "rust-anything/bridge@1", "root": str(root)}))
            with mock.patch.object(GATES.APP, "closure", return_value=[unit]), self.assertRaises(ValueError):
                GATES.isolated_sources(project, root / "stage")


if __name__ == "__main__":
    unittest.main()
