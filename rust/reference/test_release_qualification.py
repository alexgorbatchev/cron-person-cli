"""Controller failure/provenance contracts; no native acceptance is inferred here."""
import copy
import importlib.util
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import zipfile


SPEC = importlib.util.spec_from_file_location("release_qualification", Path(__file__).with_name("release-qualification.py"))
QUALIFY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(QUALIFY)
REVISION = "0123456789abcdef" * 2 + "01234567"
VERSION = QUALIFY.qualification_version(REVISION)


class ControllerContracts(unittest.TestCase):
    def setUp(self):
        self.fixture = tempfile.TemporaryDirectory(prefix="release-controller-contract-")
        self.addCleanup(self.fixture.cleanup)
        self.root = Path(self.fixture.name)

    def proof(self, target):
        host, arch = QUALIFY.HOSTS[target.key]
        linker = {"sha256": "linker-sha256", "target_rustflags": QUALIFY.MUSL_FLAGS,
                  "self_contained_objects": dict.fromkeys(QUALIFY.MUSL_OBJECTS, "crt-sha256")}
        return {"target": target.key, "triple": target.triple, "profile": QUALIFY.PROFILE,
                "complete": True, "failures": [], "revision": REVISION, "version": VERSION,
                "sources": {"build-input": "sha256"}, "notices": {"notice": "sha256"},
                "identity": {"host_triple": host, "release_triple": target.triple, "runner_arch": arch,
                             "bundled_musl_linker": linker if target.static_elf else None},
                "binary": {"target": target.triple, "version": VERSION, "native_version_executed": True},
                "commands": [{"name": name, "status": 0} for name in QUALIFY.REQUIRED_COMMANDS],
                "archives": dict.fromkeys(target.archives(VERSION), "archive-sha256")}

    def write_proofs(self):
        paths = []
        for target in QUALIFY.RELEASE.TARGETS:
            directory = self.root / target.key
            directory.mkdir(parents=True)
            path = directory / "native-result.json"
            QUALIFY.write_json(path, self.proof(target))
            paths.append(path)
        return paths

    def test_failed_owned_command_retains_output_and_does_not_suppress_next_check(self):
        run = QUALIFY.Run(self.root / "evidence")
        failed = run.check("failed", [sys.executable, "-c",
                           "import sys; print('first'); print('problem', file=sys.stderr); sys.exit(7)"])
        self.assertIsNone(failed)
        newline = os.linesep.encode()
        self.assertEqual(run.check("independent", [sys.executable, "-c", "print('next')"]), b"next" + newline)
        self.assertEqual(run.failures[0]["name"], "failed")
        self.assertEqual([entry["status"] for entry in run.commands], [7, 0])
        self.assertEqual((run.reports / "failed.stdout.log").read_bytes(), b"first" + newline)
        self.assertIn(b"problem", (run.reports / "failed.stderr.log").read_bytes())

    def test_reusing_evidence_cannot_reuse_an_old_linked_binary(self):
        directory = self.root / "old"
        directory.mkdir()
        with self.assertRaises(FileExistsError):
            QUALIFY.Run(directory)

    def test_aggregate_requires_existing_go_verifier_even_after_missing_host_proof(self):
        run = QUALIFY.Run(self.root / "aggregate-evidence")
        run.command = mock.Mock(return_value=REVISION.encode())
        run.check = mock.Mock(return_value=None)
        assets = self.root / "downloaded-assets"
        with mock.patch.object(QUALIFY, "Run", return_value=run), mock.patch.object(
                QUALIFY, "host_reports", side_effect=QUALIFY.RELEASE.ReleaseError("missing host proof")):
            failures = QUALIFY.aggregate(run.state, assets, self.root / "reports")
        self.assertEqual(failures[0]["name"], "native-host-proofs")
        self.assertEqual([call.args[0] for call in run.check.call_args_list], [
            "all-target-checksums", "all-target-verify-assets", "existing-go-release-verifier"])
        call = run.check.call_args_list[-1]
        self.assertEqual(call.args[1], ["go", "test", "-v", "-count=1", "-timeout=180s",
                                      "-run", "^TestNativeReleaseAssets$", "./scripts/verify-release"])
        self.assertEqual(call.args[3]["CRON_PERSON_REQUIRE_NATIVE_RELEASE_ASSETS"], "1")
        self.assertEqual(call.args[3]["CRON_PERSON_NATIVE_RELEASE_ASSETS"], str(assets.resolve()))
        self.assertEqual(call.args[3]["CRON_PERSON_NATIVE_RELEASE_VERSION"], VERSION)

    def test_host_inventory_requires_all_six_independent_proofs(self):
        paths = self.write_proofs()
        self.assertEqual(set(QUALIFY.host_reports(self.root, REVISION, VERSION)), set(QUALIFY.HOSTS))
        paths[-1].unlink()
        with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "missing=.*windows/arm64"):
            QUALIFY.host_reports(self.root, REVISION, VERSION)

    def test_proof_rejects_skipped_linked_checks_wrong_inputs_and_native_failure(self):
        paths = self.write_proofs()
        original = json.loads(paths[0].read_text())
        variants = []
        for field, value in (("complete", False), ("version", "0.0.1"), ("revision", "a" * 40),
                             ("failures", [{"name": "build", "error": "missing"}]),
                             ("notices", None), ("archives", {}), ("commands", [])):
            variant = copy.deepcopy(original)
            variant[field] = value
            variants.append(variant)
        for section, field, value in (("binary", "native_version_executed", False),
                                      ("binary", "target", "wrong-target"),
                                      ("identity", "host_triple", "cross-compiler"),
                                      ("profile", "lto", False)):
            variant = copy.deepcopy(original)
            variant[section][field] = value
            variants.append(variant)
        for variant in variants:
            with self.subTest(variant=variant):
                QUALIFY.write_json(paths[0], variant)
                with self.assertRaises(QUALIFY.RELEASE.ReleaseError):
                    QUALIFY.host_reports(self.root, REVISION, VERSION)
        QUALIFY.write_json(paths[0], original)
        duplicate = self.root / "duplicate"
        duplicate.mkdir()
        QUALIFY.write_json(duplicate / "native-result.json", original)
        with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "duplicate"):
            QUALIFY.host_reports(self.root, REVISION, VERSION)

    def test_same_commit_with_different_working_bytes_fails(self):
        paths = self.write_proofs()
        value = json.loads(paths[0].read_text())
        value["sources"]["build-input"] = "different-bytes"
        QUALIFY.write_json(paths[0], value)
        with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "identical source bytes"):
            QUALIFY.host_reports(self.root, REVISION, VERSION)

    def test_nondefault_version_is_bound_to_full_revision(self):
        self.assertEqual(VERSION, "1.2.3-qualification.1+0123456789ab")
        for bad in ("", "abc", "../" + "a" * 37, "A" * 40, "a" * 64):
            with self.assertRaises(QUALIFY.RELEASE.ReleaseError):
                QUALIFY.qualification_version(bad)

    def test_musl_linker_uses_only_pinned_target_objects_and_scoped_flags(self):
        target = QUALIFY.RELEASE.target_for("linux/arm64")
        host = QUALIFY.HOSTS[target.key][0]
        linker = self.root / "lib/rustlib" / host / "bin/rust-lld"
        linker.parent.mkdir(parents=True)
        linker.write_bytes(b"unit configuration fixture; never executed")
        objects = self.root / "lib/rustlib" / target.triple / "lib/self-contained"
        objects.mkdir(parents=True)
        for name in QUALIFY.MUSL_OBJECTS:
            (objects / name).write_bytes(name.encode())
        run = SimpleNamespace(command=mock.Mock(side_effect=[str(self.root).encode(), b"LLD fixture"]), env={})
        result = QUALIFY.self_contained_musl(run, host, target)
        self.assertEqual(result["sha256"], QUALIFY.digest(linker))
        self.assertEqual(set(result["self_contained_objects"]), QUALIFY.MUSL_OBJECTS)
        self.assertEqual(run.env, {"CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER": str(linker),
                                  "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS": QUALIFY.MUSL_FLAGS})
        (objects / "libc.a").unlink()
        run = SimpleNamespace(command=mock.Mock(return_value=str(self.root).encode()), env={})
        with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "inventory is incomplete"):
            QUALIFY.self_contained_musl(run, host, target)
        self.assertEqual(run.env, {})

    def test_packaged_notices_must_be_present_once_with_exact_bytes(self):
        source = self.root / "source"
        names = ("rust/app/THIRD_PARTY_NOTICES.txt", "cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt")
        for name in names:
            path = source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes((name + "\nlicense bytes\n").encode())
        tar_path = self.root / "candidate.tar.gz"
        with tarfile.open(tar_path, "w:gz") as archive:
            for name in names:
                archive.add(source / name, arcname=name)
        zip_path = self.root / "candidate.zip"
        with zipfile.ZipFile(zip_path, "w") as archive:
            for name in names:
                archive.write(source / name, name)
        with mock.patch.object(QUALIFY, "ROOT", source):
            self.assertEqual(set(QUALIFY.verify_packaged_notices([tar_path, zip_path])), set(names))
            with zipfile.ZipFile(zip_path, "w") as archive:
                archive.writestr(names[0], b"wrong bytes")
            with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "notice bytes differ"):
                QUALIFY.verify_packaged_notices([zip_path])


if __name__ == "__main__":
    unittest.main(verbosity=2)
