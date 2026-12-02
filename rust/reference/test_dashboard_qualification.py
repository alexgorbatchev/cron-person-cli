"""Current asset expectations retain the frozen HTTP protocol corpus."""
import importlib.util
from pathlib import Path
import shutil
import tempfile
import tomllib
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("dashboard_qualification",
    Path(__file__).with_name("dashboard-qualification.py"))
DASHBOARD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DASHBOARD)


def identity(root):
    return {str(path.relative_to(root)): DASHBOARD.digest(path)
        for path in root.rglob("*") if path.is_file()}


class StaticAssetTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.copied = self.root / "corpus"
        shutil.copytree(DASHBOARD.BASELINE, self.copied)
        self.assets = self.root / "cmd/cron-person/dashboard-assets"
        shutil.copytree(DASHBOARD.ROOT / "cmd/cron-person/dashboard-assets", self.assets)

    def prepare(self):
        with patch.object(DASHBOARD, "ROOT", self.root):
            return DASHBOARD.prepare_static_assets(self.copied)

    def test_only_current_static_representations_and_two_paths_change(self):
        original = identity(DASHBOARD.BASELINE)
        before = identity(self.copied)
        requests = {path.name: tomllib.loads(path.read_text())
            for path in (self.copied / "http").glob("*.toml")}
        receipt = self.prepare()
        after = identity(self.copied)
        changed = {name for name in before if before[name] != after[name]}
        expected = {"http/" + case["case"] + ".body" for case in receipt}
        expected |= {"http/step-001-static-style.toml", "http/step-002-static-script.toml"}
        self.assertEqual(changed, expected)
        self.assertEqual(set(before), set(after))
        self.assertEqual(len(requests), 337)
        for case in receipt:
            path = self.copied / "http" / (case["case"] + ".toml")
            actual = tomllib.loads(path.read_text())
            expected_request = requests[path.name]
            expected_request["request"]["path"] = case["path"]
            self.assertEqual(actual, expected_request)
            self.assertEqual(path.with_suffix(".body").read_bytes(),
                (self.assets / case["asset"]).read_bytes())
            self.assertEqual(case["asset_sha256"], case["after"]["body"])
        self.assertEqual(identity(DASHBOARD.BASELINE), original)
        self.prepare()
        self.assertEqual(identity(self.copied), after)

    def test_expectations_come_from_assets_independently_of_server_output(self):
        marker = b"/* independently committed stylesheet */\n"
        links = DASHBOARD.BundleLinks((self.assets / "index.html").read_text())
        style = links.links["style"][0][2:]
        (self.assets / style).write_bytes(marker)
        self.prepare()
        body = self.copied / "http/step-001-static-style.body"
        self.assertEqual(body.read_bytes(), marker)
        self.assertNotEqual(body.read_bytes(), b"wrong server bytes")

    def test_missing_or_symlinked_asset_is_rejected(self):
        source = self.assets / "THIRD_PARTY_NOTICES.txt"
        source.unlink()
        with self.assertRaisesRegex(ValueError, "regular committed asset"):
            self.prepare()
        source.symlink_to(self.assets / "index.html")
        with self.assertRaisesRegex(ValueError, "regular committed asset"):
            self.prepare()

    def test_ambiguous_external_and_traversing_links_are_rejected(self):
        for link in ('<script src="./a.js"></script><script src="./b.js"></script>',
                '<script src="https://example.com/a.js"></script>',
                '<script src="./../a.js"></script>', '<script src="./a\\b.js"></script>'):
            with self.subTest(link=link):
                (self.assets / "index.html").write_text('<link rel="stylesheet" href="./a.css">' + link)
                with self.assertRaises(ValueError):
                    self.prepare()

    def test_unexpected_request_cannot_be_rewritten(self):
        path = self.copied / "http/step-000-static-index.toml"
        path.write_text(path.read_text().replace('method = "GET"', 'method = "POST"'))
        with self.assertRaisesRegex(ValueError, "unexpected static replay request"):
            self.prepare()

    def test_original_corpus_cannot_be_prepared_in_place(self):
        with self.assertRaisesRegex(ValueError, "disposable corpus copy"):
            DASHBOARD.prepare_static_assets(DASHBOARD.BASELINE)


if __name__ == "__main__":
    unittest.main()
