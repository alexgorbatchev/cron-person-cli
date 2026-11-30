"""Exercise source-identity refusal paths without compiling or executing Rust."""

import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("lift_source", Path(__file__).with_name("application-lift-source.py"))
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class SourceIdentityTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="lift-identity-")
        self.addCleanup(self.temp.cleanup)
        self.repo = Path(self.temp.name) / "repo"
        self.source = Path(self.temp.name) / "source"
        (self.repo / "rust/tooling").mkdir(parents=True)
        (self.source / "src").mkdir(parents=True)
        self.manifest = {
            "schema": "cron-person/application-lift-patch@1",
            "upstreamCommit": "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b",
            "patchesInOrder": [],
            "files": [
                {"path": "src/old.rs", "beforeSha256": self.sha(b"old\n")},
                {"path": "src/new.rs", "beforeSha256": None},
            ],
            "combinedSourceSha256": {
                "src/old.rs": self.sha(b"new\n"),
                "src/new.rs": self.sha(b"added\n"),
                "src/managed.rs": self.sha(b"managed\n"),
            },
        }
        for name in ("source-attribution", "managed-reference", "application-lift"):
            relative = f"rust/tooling/{name}.patch"
            (self.repo / relative).write_bytes(name.encode())
            self.manifest["patchesInOrder"].append({"path": relative, "sha256": self.sha(name.encode())})
        self.write_manifest()
        (self.source / "src/old.rs").write_bytes(b"old\n")

    @staticmethod
    def sha(data):
        return hashlib.sha256(data).hexdigest()

    def write_manifest(self):
        (self.repo / "rust/tooling/application-lift-manifest.json").write_text(json.dumps(self.manifest))

    def test_preimages_and_complete_composition(self):
        self.assertEqual(MODULE.verify(self.repo, self.source, "preimages")["verifiedSourceFiles"], 2)
        for name, content in (("old", b"new\n"), ("new", b"added\n"), ("managed", b"managed\n")):
            (self.source / f"src/{name}.rs").write_bytes(content)
        result = MODULE.verify(self.repo, self.source, "final")
        self.assertEqual(result["verifiedSourceFiles"], 3)
        self.assertIs(result["runtimeAcceptance"], False)
        (self.source / "src/managed.rs").write_bytes(b"lost parent change\n")
        with self.assertRaisesRegex(ValueError, "final source differs: src/managed.rs"):
            MODULE.verify(self.repo, self.source, "final")

    def test_changed_preimage_and_new_path_collision_are_refused(self):
        (self.source / "src/old.rs").write_bytes(b"other\n")
        with self.assertRaisesRegex(ValueError, "preimages source differs"):
            MODULE.verify(self.repo, self.source, "preimages")
        (self.source / "src/old.rs").write_bytes(b"old\n")
        (self.source / "src/new.rs").mkdir()
        with self.assertRaisesRegex(ValueError, "new source already exists"):
            MODULE.verify(self.repo, self.source, "preimages")

    def test_patch_tampering_and_reordering_are_refused(self):
        (self.repo / "rust/tooling/application-lift.patch").write_bytes(b"unreviewed")
        with self.assertRaisesRegex(ValueError, "patch digest differs"):
            MODULE.verify(self.repo, self.source, "preimages")
        (self.repo / "rust/tooling/application-lift.patch").write_bytes(b"application-lift")
        self.manifest["patchesInOrder"].reverse()
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "patch order differs"):
            MODULE.verify(self.repo, self.source, "preimages")

    def test_source_links_and_parent_traversal_are_refused(self):
        target = self.source / "src/old.rs"
        target.unlink()
        target.symlink_to(self.repo / "rust/tooling/application-lift.patch")
        with self.assertRaisesRegex(ValueError, "source symlink"):
            MODULE.verify(self.repo, self.source, "preimages")
        self.manifest["files"][0]["path"] = "../outside.rs"
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "invalid source path"):
            MODULE.verify(self.repo, self.source, "preimages")

    def test_missing_inventory_and_duplicate_paths_are_refused(self):
        self.manifest["files"].append(self.manifest["files"][0])
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "duplicate lift source path"):
            MODULE.verify(self.repo, self.source, "preimages")
        self.manifest["files"].pop()
        self.manifest["combinedSourceSha256"].pop("src/new.rs")
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "incomplete composed source inventory"):
            MODULE.verify(self.repo, self.source, "final")


if __name__ == "__main__":
    unittest.main()
