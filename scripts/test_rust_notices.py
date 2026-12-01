"""Offline contracts for the dependency source notice inventory."""

from __future__ import annotations

import copy
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock


SPEC = importlib.util.spec_from_file_location("rust_notices", Path(__file__).with_name("rust_notices.py"))
notices = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(notices)


class NoticeTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.repository = self.root / "repository"
        self.repository.mkdir()
        self.lockfile = self.repository / "Cargo.lock"
        self.packages, self.nodes = [], []
        self.app = self.package("app", source=None)

    def package(self, name, *, source="registry+https://example.invalid/index", version="1.0.0"):
        directory = (self.repository if source is None else self.root) / name
        directory.mkdir()
        manifest = directory / "Cargo.toml"
        manifest.write_text("[package]\n", encoding="utf-8")
        identity = f"{source or 'path+' + str(directory)}#{name}@{version}"
        package = {"id": identity, "name": name, "version": version, "source": source,
                   "manifest_path": str(manifest), "license": "MIT", "license_file": None,
                   "repository": "https://example.invalid/source"}
        self.packages.append(package)
        self.nodes.append({"id": identity, "features": [], "deps": []})
        if source:
            (directory / "LICENSE").write_bytes(b"Copyright Example\r\nPermission granted.\r\n")
        return package

    def dependency(self, parent, child, *, name=None, kind=None, target=None):
        node = next(node for node in self.nodes if node["id"] == parent["id"])
        node["deps"].append({"pkg": child["id"], "name": name or child["name"],
                             "dep_kinds": [{"kind": kind, "target": target}]})

    def document(self):
        self.lockfile.write_text("\n".join(
            "[[package]]\nname = " + json.dumps(package["name"])
            + "\nversion = " + json.dumps(package["version"])
            + ("\nsource = " + json.dumps(package["source"]) + '\nchecksum = "abcd"'
               if package["source"] else "")
            for package in self.packages), encoding="utf-8")
        return {"packages": copy.deepcopy(self.packages), "resolve": {
            "root": self.app["id"], "nodes": copy.deepcopy(self.nodes)}}

    def inventory(self, document=None):
        return notices.inventory(document or self.document(), self.repository, self.lockfile)

    def test_all_normal_and_build_target_edges_without_dev_only_packages(self):
        normal, build, development = (self.package(name) for name in ("normal", "build", "dev"))
        self.dependency(self.app, normal, name="renamed", target="cfg(windows)")
        self.dependency(self.app, normal, target="cfg(unix)")
        self.dependency(self.app, build, kind="build")
        self.dependency(self.app, development, kind="dev")
        report, _ = self.inventory()
        self.assertEqual([p["name"] for p in report["third_party_packages"]], ["build", "normal"])
        self.assertEqual({(e["name"], e["kind"], e["target"]) for e in report["edges"]},
                         {("renamed", "normal", "cfg(windows)"),
                          ("normal", "normal", "cfg(unix)"), ("build", "build", None)})
        self.assertEqual(report["local_packages"][0]["id"],
                         "path+repository:app/Cargo.toml#app@1.0.0")
        self.assertNotIn(str(self.root), notices.render(report, {}).decode())

    def test_deterministic_metadata_order_and_exact_byte_deduplication(self):
        first, second = self.package("first"), self.package("second")
        for package in (first, second):
            self.dependency(self.app, package)
        data = b"notice without final newline\r\nsecond line"
        (Path(first["manifest_path"]).parent / "NOTICE").write_bytes(data)
        (Path(second["manifest_path"]).parent / "COPYRIGHT").write_bytes(data)
        document = self.document()
        report, blocks = self.inventory(document)
        self.assertEqual(len(blocks), 2)
        sha = notices.digest(data)
        self.assertEqual(blocks[sha], data)
        rendered = notices.render(report, blocks)
        self.assertTrue(rendered.endswith(b"===\n"))
        self.assertFalse(rendered.endswith(b"\n\n"))
        marker = f"=== BEGIN TEXT sha256={sha} bytes={len(data)} ===\n".encode()
        start = rendered.index(marker) + len(marker)
        self.assertEqual(rendered[start:start + len(data)], data)
        document["packages"].reverse()
        document["resolve"]["nodes"].reverse()
        for node in document["resolve"]["nodes"]:
            node["deps"].reverse()
        reverse_report, reverse_blocks = self.inventory(document)
        self.assertEqual(notices.render(reverse_report, reverse_blocks), rendered)

    def test_declared_nested_license_and_root_attribution_are_retained(self):
        package = self.package("nested")
        self.dependency(self.app, package)
        root = Path(package["manifest_path"]).parent
        (root / "LICENSE").unlink()
        (root / "legal").mkdir()
        (root / "legal/terms.txt").write_bytes(b"Exact declared grant\n")
        for name in ("AUTHORS", "COPYRIGHT", "NOTICES.md"):
            (root / name).write_bytes(name.encode())
        package["license_file"] = "legal/terms.txt"
        package["license"] = None
        report, blocks = self.inventory()
        record = report["third_party_packages"][0]
        self.assertEqual([text["path"] for text in record["texts"]],
                         ["AUTHORS", "COPYRIGHT", "NOTICES.md", "legal/terms.txt"])
        self.assertEqual({blocks[text["sha256"]] for text in record["texts"]},
                         {b"AUTHORS", b"COPYRIGHT", b"NOTICES.md", b"Exact declared grant\n"})

    def test_spdx_without_a_shipped_license_source_fails(self):
        package = self.package("missing")
        root = Path(package["manifest_path"]).parent
        (root / "LICENSE").unlink()
        (root / "AUTHORS").write_bytes(b"Names alone are not an established license source.")
        with self.assertRaisesRegex(notices.NoticeError, "no shipped root LICENSE/COPYING"):
            notices.texts(package)

    def test_nonstandard_license_source_requires_version_and_explicit_reference(self):
        package = self.package("r-efi", version="6.0.0")
        root = Path(package["manifest_path"]).parent
        (root / "LICENSE").unlink()
        data = b"Copyright and exact permission grant.\n"
        (root / "AUTHORS").write_bytes(data)
        (root / "README.md").write_bytes(b"See AUTHORS file for details.\n")
        files, discovery = notices.texts(package)
        self.assertEqual(files, [("AUTHORS", data)])
        self.assertEqual(discovery["reference"], "README.md")
        (root / "README.md").write_bytes(b"No licensing reference here.\n")
        with self.assertRaisesRegex(notices.NoticeError, "reference is absent"):
            notices.texts(package)
        package["version"] = "6.0.1"
        with self.assertRaisesRegex(notices.NoticeError, "no shipped root LICENSE/COPYING"):
            notices.texts(package)

    def test_missing_empty_invalid_and_escaping_files_fail(self):
        root = self.repository
        for data, message in ((b" \n", "empty"), (b"\xff", "not UTF-8")):
            path = root / "LICENSE"
            path.write_bytes(data)
            with self.assertRaisesRegex(notices.NoticeError, message):
                notices.source_file(root, path)
        outside = self.root / "outside"
        outside.write_bytes(b"license")
        for path in (root / "missing", root / ".." / "outside"):
            with self.assertRaisesRegex(notices.NoticeError, "unavailable or escaping"):
                notices.source_file(root, path)
        link = root / "link"
        try:
            link.symlink_to(outside)
        except OSError:
            return  # Some Windows hosts do not grant symlink creation to tests.
        with self.assertRaisesRegex(notices.NoticeError, "unavailable or escaping"):
            notices.source_file(root, link)

    def test_enabled_bridge_and_missing_registry_checksum_fail(self):
        package = self.package("dependency")
        self.dependency(self.app, package)
        document = self.document()
        document["resolve"]["nodes"][0]["features"] = ["bridge"]
        with self.assertRaisesRegex(notices.NoticeError, "app 1.0.0: bridge feature is enabled"):
            self.inventory(document)
        document["resolve"]["nodes"][0]["features"] = []
        self.lockfile.write_text(self.lockfile.read_text().replace('checksum = "abcd"', ""))
        with self.assertRaisesRegex(notices.NoticeError, "no Cargo.lock checksum"):
            self.inventory(document)

    def test_inventory_aggregates_missing_package_sources(self):
        for name in ("first", "second"):
            package = self.package(name)
            self.dependency(self.app, package)
            (Path(package["manifest_path"]).parent / "LICENSE").unlink()
        with self.assertRaises(notices.NoticeError) as caught:
            self.inventory()
        self.assertIn("first 1.0.0:", str(caught.exception))
        self.assertIn("second 1.0.0:", str(caught.exception))

    def test_check_mode_does_not_create_or_rewrite_output(self):
        output = self.repository / "notices.txt"
        with self.assertRaisesRegex(notices.NoticeError, "missing notice inventory"):
            notices.write_or_check(output, b"expected", True)
        self.assertFalse(output.exists())
        output.write_bytes(b"stale")
        with self.assertRaisesRegex(notices.NoticeError, "stale notice inventory"):
            notices.write_or_check(output, b"expected", True)
        self.assertEqual(output.read_bytes(), b"stale")
        notices.write_or_check(output, b"expected", False)
        notices.write_or_check(output, b"expected", True)

    def test_metadata_is_locked_offline_and_disables_default_features(self):
        manifest = self.repository / "app/Cargo.toml"
        reply = mock.Mock(returncode=0, stdout=b'{"packages": []}', stderr=b"")
        with mock.patch.object(notices.subprocess, "run", return_value=reply) as run:
            self.assertEqual(notices.metadata(manifest), {"packages": []})
        self.assertEqual(run.call_args.args[0], [
            "cargo", "metadata", "--format-version", "1", "--locked", "--offline",
            "--no-default-features", "--manifest-path", str(manifest)])
        reply.returncode, reply.stderr = 101, b"crate is absent from offline cache\n"
        with mock.patch.object(notices.subprocess, "run", return_value=reply):
            with self.assertRaisesRegex(notices.NoticeError, "crate is absent from offline cache"):
                notices.metadata(manifest)

    def test_explicit_output_preserves_packaged_notice_and_checks_candidate(self):
        candidate = self.repository / "candidate.txt"
        packaged = self.repository / "rust/app/THIRD_PARTY_NOTICES.txt"
        packaged.parent.mkdir(parents=True)
        packaged.write_bytes(b"previous packaged notice")
        document = self.document()
        with mock.patch.object(notices, "ROOT", self.repository), \
                mock.patch.object(notices, "metadata", return_value=document), \
                mock.patch.object(notices, "inventory", return_value=(
                    {"third_party_packages": [], "local_packages": [], "edges": []}, {})):
            self.assertEqual(notices.main(["--output", str(candidate)]), 0)
            self.assertTrue(candidate.read_bytes())
            self.assertEqual(notices.main(["--output", str(candidate), "--check"]), 0)
            candidate.write_bytes(b"stale")
            self.assertEqual(notices.main(["--output", str(candidate), "--check"]), 1)
            self.assertEqual(candidate.read_bytes(), b"stale")
        self.assertEqual(packaged.read_bytes(), b"previous packaged notice")


if __name__ == "__main__":
    unittest.main()
