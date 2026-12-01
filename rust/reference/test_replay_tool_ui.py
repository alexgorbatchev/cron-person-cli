"""Exercise the capture's real PTY and failure evidence without project execution."""

import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("replay_tool_ui", Path(__file__).with_name("replay-tool-ui.py"))
UI = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(UI)


class CaptureTests(unittest.TestCase):
    def test_real_terminal_dimensions_and_failed_output_are_retained(self):
        with tempfile.TemporaryDirectory(prefix="replay-tool-pty-") as directory:
            destination = Path(directory) / "terminal.ansi"
            code = "import os; s=os.get_terminal_size(); print(os.isatty(1),s.columns,s.lines)"
            result = UI.capture([sys.executable, "-c", code], destination, 80, 40)
            self.assertEqual(destination.read_bytes(), b"True 80 40\r\n")
            self.assertEqual(result["exit"], 0)
            with self.assertRaisesRegex(ValueError, "command failed"):
                UI.capture([sys.executable, "-c", "print('partial'); raise SystemExit(3)"], destination, 100, 40)
            self.assertEqual(destination.read_bytes(), b"partial\r\n")


if __name__ == "__main__":
    unittest.main()
