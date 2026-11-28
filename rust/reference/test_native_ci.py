"""Hermetic failure-path tests for the migration CI controller."""
import argparse
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("native_ci", Path(__file__).with_name("native-ci.py"))
native_ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native_ci)


class ControllerTests(unittest.TestCase):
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

    def test_hung_process_is_killed_and_reaped(self):
        children = []
        original = subprocess.Popen
        def spawn(*args, **kwargs):
            child = original(*args, **kwargs)
            children.append(child)
            return child
        with patch.object(native_ci.subprocess, "Popen", side_effect=spawn):
            with self.assertRaises(subprocess.TimeoutExpired):
                self.runner.command("timeout", [sys.executable, "-c", "import time; time.sleep(30)"], timeout=0.1)
        self.assertIsNotNone(children[0].poll())
        self.assertFalse((self.runner.state / "timeout.log").exists())


if __name__ == "__main__":
    unittest.main()
