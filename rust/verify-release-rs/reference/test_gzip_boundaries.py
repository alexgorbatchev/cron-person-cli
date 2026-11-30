"""Input and capture-plumbing contracts; synthetic replies establish no decoder parity."""
import base64
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("verifier_gzip_inputs", HERE / "gzip_boundaries.py")
gzip = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gzip)


class InputContracts(unittest.TestCase):
    def test_all_inputs_retain_real_wire_bytes_and_content_lengths(self):
        self.assertEqual(len(gzip.cases()), 38)
        self.assertEqual(len(gzip.window_cases()), 1)
        inputs = gzip.cases() + gzip.window_cases()
        self.assertEqual(len({case["id"] for case in inputs}), 39)
        for case in inputs:
            self.assertEqual(case["input"]["op"], "http-read")
            self.assertNotIn("reply", case)
            self.assertNotIn("expected", case)
            wire = base64.b64decode(case["routes"]["/"]["raw_response"], validate=True)
            headers, body = wire.split(b"\r\n\r\n", 1)
            fields = dict(line.split(b": ", 1) for line in headers.split(b"\r\n")[1:])
            self.assertEqual(fields[b"Content-Encoding"], b"gzip")
            self.assertEqual(int(fields[b"Content-Length"]), len(body))

    def test_window_capture_retains_three_actual_transport_results(self):
        calls = []
        def invoke(command, cases, **options):
            calls.append((command, cases))
            return [{"id": cases[0]["id"], "reply": {"error": "synthetic capture plumbing", "value": "partial"}}]
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-window-capture-test-") as temporary:
            output = Path(temporary) / "evidence"
            summary = gzip.record(output, {"receipt": {"test": "synthetic"}, "binary": sys.executable},
                                  [sys.executable], {"invoke": invoke, "ROOT": HERE.parents[2],
                                                    "__file__": str(HERE / "qualify.py")}, window=True)
            self.assertEqual(summary, {"cases": 1, "differences": [], "unstable_originals": [], "ordering_waivers": []})
            self.assertEqual(len(calls), 3)
            self.assertTrue(all(cases == gzip.window_cases() for _, cases in calls))
            self.assertEqual((output / "inputs.jsonl").read_bytes(), gzip.WINDOW_INPUTS.read_bytes())
            for label in ("original-1", "original-2", "candidate"):
                observed = [json.loads(line) for line in (output / (label + ".jsonl")).read_text().split("\n") if line]
                self.assertEqual(observed[0]["reply"]["value"], "partial")

    def test_capture_failure_keeps_provenance_inputs_and_completed_cases(self):
        root = HERE.parents[2]
        calls = []
        def invoke(command, cases, **options):
            calls.append(cases[0]["id"])
            self.assertEqual(options["base_environment"]["TZ"], "UTC")
            if len(calls) == 2:
                raise RuntimeError("synthetic transport failure")
            return [{"id": cases[0]["id"], "reply": {"value": "synthetic guard observation"}}]
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-capture-test-") as temporary:
            output = Path(temporary) / "evidence"
            with self.assertRaisesRegex(RuntimeError, "synthetic transport failure"):
                gzip.record(output, {"receipt": {"test": "synthetic"}, "binary": sys.executable},
                            [sys.executable], {"invoke": invoke, "ROOT": root, "__file__": str(HERE / "qualify.py")})
            self.assertEqual((output / "inputs.jsonl").read_bytes(), gzip.INPUTS.read_bytes())
            self.assertEqual(json.loads((output / "provenance.json").read_text())["candidate_sha256"],
                             gzip.sha(Path(sys.executable)))
            retained = [json.loads(line) for line in (output / "original-1.jsonl").read_text().split("\n") if line]
            self.assertEqual([row["id"] for row in retained], calls[:1])
            self.assertFalse((output / "diff.json").exists())


if __name__ == "__main__":
    unittest.main()
