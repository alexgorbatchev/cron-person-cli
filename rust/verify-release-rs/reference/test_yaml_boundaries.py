"""Input integrity and replay plumbing; these checks establish no Rust parity."""
import base64
import importlib.util
import json
from pathlib import Path
import unittest


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


HERE = Path(__file__).resolve().parent
yaml = load("verifier_yaml_extension", HERE / "yaml_boundaries.py")
original = load("verifier_retained_cases", HERE / "qualify.py")


class InputContracts(unittest.TestCase):
    def test_frozen_inputs_are_separate_and_reproducible(self):
        rows = yaml.cases()
        self.assertEqual(rows, yaml.generate_cases())
        self.assertEqual(len(rows), 94)
        ids = {row["id"] for row in rows}
        self.assertEqual(len(ids), len(rows))
        self.assertFalse(ids & {row["id"] for row in original.cases()})
        self.assertFalse(ids & {row["id"] for row in original.review_module().cases(vars(original))})
        for row in rows:
            self.assertEqual(set(row["input"]), {"op", "data"})
            self.assertEqual(row["input"]["op"], "config")
            base64.b64decode(row["input"]["data"], validate=True)

    def test_raw_encodings_and_invalid_bytes_survive_json_transport(self):
        rows = {row["id"]: base64.b64decode(row["input"]["data"]) for row in yaml.cases()}
        self.assertTrue(rows["yaml-extension-utf-16-be"].startswith(b"\xfe\xff"))
        self.assertTrue(rows["yaml-extension-utf-16-le"].startswith(b"\xff\xfe"))
        self.assertEqual(rows["yaml-extension-utf8-surrogate"], b"\xed\xa0\x80")
        self.assertEqual(rows["yaml-extension-utf16-low"], b"\xff\xfe\x00\xdc")
        self.assertNotIn("reply", json.dumps(yaml.cases()))


if __name__ == "__main__":
    unittest.main()
