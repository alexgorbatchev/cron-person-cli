"""Controller failure/provenance contracts; no native acceptance is inferred here."""
import copy
import importlib.util
import io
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
        expected = QUALIFY.HISTORY.expected_identity()
        root = r"C:\host\Go" if target.goos == "windows" else "/host/" + target.key + "/go"
        history = {"schema": 2, "installed_goroot": root, "compiled_goroot": root,
                   "shared_sources": QUALIFY.HISTORY.shared_source_identity(),
                   "GOVERSION": expected["go_version"], "sources": expected["sources"],
                   "GOFLAGS": "", "GOEXPERIMENT": "", "GOENV": "off", "GOTOOLCHAIN": "local",
                   "zoneinfo_zip_sha256": None if target.goos == "windows" else "a" * 64}
        return {"target": target.key, "triple": target.triple, "profile": QUALIFY.PROFILE,
                "complete": True, "failures": [], "revision": REVISION, "version": VERSION,
                "sources": {"build-input": "sha256"}, "notices": {"notice": "sha256"},
                "identity": {"host_triple": host, "release_triple": target.triple, "runner_arch": arch,
                             "bundled_musl_linker": linker if target.static_elf else None},
                "binary": {"target": target.triple, "version": VERSION, "native_version_executed": True},
                "history_build": history,
                "commands": [{"name": name, "status": 0,
                              "argv": list(QUALIFY.HISTORY.CAPTURE_ARGV) if name == QUALIFY.HISTORY.CAPTURE_NAME else []}
                             for name in QUALIFY.REQUIRED_COMMANDS],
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

    def test_cleanup_failure_preserves_actual_timeout_and_nonzero_output(self):
        original_stop = QUALIFY.RELEASE.stop_owned
        for timeout_case in (True, False):
            run = QUALIFY.Run(self.root / ("timeout" if timeout_case else "exit"))
            children = []

            def cleanup_then_fail(process):
                children.append(process)
                original_stop(process)
                raise PermissionError("injected cleanup permission failure")

            script = ("import os,time; os.write(1,b'partial\\xff\\n'); "
                      "os.write(2,b'diagnostic\\xfe\\n'); " +
                      ("time.sleep(30)" if timeout_case else "raise SystemExit(7)"))
            try:
                with mock.patch.object(QUALIFY.RELEASE, "stop_owned", cleanup_then_fail):
                    self.assertIsNone(run.check("actual-failure", [sys.executable, "-c", script], 1))
                self.assertEqual(len(children), 1)
                self.assertIsNotNone(children[0].poll())
                self.assertEqual((run.reports / "actual-failure.stdout.log").read_bytes(), b"partial\xff\n")
                self.assertEqual((run.reports / "actual-failure.stderr.log").read_bytes(), b"diagnostic\xfe\n")
                failure = run.failures[0]["error"]
                self.assertIn("timed out" if timeout_case else "exit status 7", failure)
                self.assertIn("owned command cleanup failed: PermissionError: injected cleanup permission failure", failure)
                self.assertEqual((run.reports / "actual-failure-failure.log").read_text(), failure + "\n")
                self.assertEqual(run.commands[0]["status"], None if timeout_case else 7)
                self.assertEqual(run.check("independent", [sys.executable, "-c", "print('next')"]),
                                 b"next" + os.linesep.encode())
            finally:
                for child in children:
                    if child.poll() is None:
                        original_stop(child)

    def test_cancellation_preserves_raw_command_output_and_cleanup_note_at_cli_boundary(self):
        run = QUALIFY.Run(self.root / "cancelled")
        error = QUALIFY.RELEASE.CommandCancelled(15)
        error.stdout, error.stderr = b"partial\xff\n", b"diagnostic\xfe\n"
        error.add_note("owned command cleanup failed: PermissionError: denied")
        with mock.patch.object(QUALIFY.RELEASE, "run_owned", side_effect=error):
            with self.assertRaises(QUALIFY.RELEASE.CommandCancelled) as raised:
                run.check("cancelled-command", ["fixture"])
        self.assertIs(raised.exception, error)
        self.assertEqual((run.reports / "cancelled-command.stdout.log").read_bytes(), error.stdout)
        self.assertEqual((run.reports / "cancelled-command.stderr.log").read_bytes(), error.stderr)
        self.assertIsNone(run.commands[0]["status"])
        self.assertEqual(run.failures, [])
        stderr = io.StringIO()
        with mock.patch.object(sys, "argv", ["release-qualification.py", "native",
                "--evidence", str(self.root / "cli"), "--target", "linux/amd64"]), \
                mock.patch.object(QUALIFY, "native", side_effect=error), \
                mock.patch.object(sys, "stderr", stderr):
            self.assertEqual(QUALIFY.main(), 143)
        self.assertEqual(stderr.getvalue(), QUALIFY.RELEASE.failure_message(error) + "\n")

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

    def test_aggregate_requires_pinned_history_schema_version_sources_and_supported_flags(self):
        paths = self.write_proofs()
        original = json.loads(paths[0].read_text())
        variants = [{key: value for key, value in original.items() if key != "history_build"}]
        for value in (None, [], {}, {"GOROOT": None, "GOVERSION": "not a Go build", "sources": {}}):
            variants.append(dict(original, history_build=value))
        for key, value in (("schema", True), ("schema", 1), ("GOVERSION", "go1.26.2"),
                           ("GOFLAGS", "-trimpath"), ("GOEXPERIMENT", "rangefunc"), ("GOTOOLCHAIN", "auto"),
                           ("sources", {}), ("shared_sources", {}), ("compiled_goroot", ""), ("zoneinfo_zip_sha256", "bad-hash")):
            variant = copy.deepcopy(original)
            variant["history_build"][key] = value
            variants.append(variant)
        for name in QUALIFY.HISTORY.shared_source_identity():
            variant = copy.deepcopy(original)
            variant["history_build"]["shared_sources"][name] = "0" * 64
            variants.append(variant)
        for name in QUALIFY.HISTORY.SOURCES:
            variant = copy.deepcopy(original)
            variant["history_build"]["sources"][name] = "0" * 64
            variants.append(variant)
        for variant in variants:
            with self.subTest(history=variant.get("history_build")):
                QUALIFY.write_json(paths[0], variant)
                with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "Go timezone"):
                    QUALIFY.host_reports(self.root, REVISION, VERSION)
        QUALIFY.write_json(paths[0], original)
        reports = QUALIFY.host_reports(self.root, REVISION, VERSION)
        # Foreign roots are opaque host paths; archive availability may differ.
        roots = {value["history_build"]["installed_goroot"] for value in reports.values()}
        self.assertGreater(len(roots), 1)
        self.assertEqual({value["history_build"]["zoneinfo_zip_sha256"] for value in reports.values()},
                         {None, "a" * 64})

    def test_aggregate_requires_one_successful_exact_environment_capture_command(self):
        paths = self.write_proofs()
        original = json.loads(paths[0].read_text())
        name = QUALIFY.HISTORY.CAPTURE_NAME
        variants = [{**original, "commands": [item for item in original["commands"] if item["name"] != name]}]
        for field, value in (("status", 1), ("status", None), ("status", False),
                             ("argv", None), ("argv", ["go", "env", "-json", "GOROOT", "GOVERSION"])):
            variant = copy.deepcopy(original)
            capture = next(item for item in variant["commands"] if item["name"] == name)
            capture[field] = value
            variants.append(variant)
        duplicate = copy.deepcopy(original)
        duplicate["commands"].append(next(item for item in duplicate["commands"] if item["name"] == name))
        variants.append(duplicate)
        for variant in variants:
            with self.subTest(commands=variant["commands"]):
                QUALIFY.write_json(paths[0], variant)
                with self.assertRaisesRegex(QUALIFY.RELEASE.ReleaseError, "command"):
                    QUALIFY.host_reports(self.root, REVISION, VERSION)

    def test_native_wrong_launcher_fails_before_build_without_auto_selection(self):
        run = QUALIFY.Run(self.root / "native-evidence")
        run.env["GOTOOLCHAIN"] = "auto"
        calls = []

        def command(name, argv, **_kwargs):
            calls.append((name, argv))
            if name == "source-revision":
                return REVISION.encode()
            self.assertEqual(name, QUALIFY.HISTORY.CAPTURE_NAME)
            self.assertEqual(argv, list(QUALIFY.HISTORY.CAPTURE_ARGV))
            self.assertEqual(run.env["GOTOOLCHAIN"], "local")
            return json.dumps({"GOROOT": "/stale-launcher/go", "GOVERSION": "go1.26.2", "GOFLAGS": "",
                               "GOENV": "off", "GOTOOLCHAIN": "local", "GOEXPERIMENT": ""}).encode()

        run.command = command
        with mock.patch.object(QUALIFY, "Run", return_value=run), \
                mock.patch.object(QUALIFY, "source_snapshot", return_value={"fixture": "bytes"}), \
                mock.patch.object(QUALIFY, "identity", return_value={"fixture": "native"}):
            failures = QUALIFY.native(run.state, "linux/amd64")
        self.assertEqual([name for name, _argv in calls], ["source-revision", QUALIFY.HISTORY.CAPTURE_NAME])
        self.assertEqual(len(failures), 1)
        self.assertIn("requires go1.26.11", failures[0]["error"])
        receipt = json.loads((run.reports / "native-result.json").read_text())
        self.assertFalse(receipt["complete"])
        self.assertNotIn("history_build", receipt)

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
        names = ("rust/go-timezone-rs/NOTICES.md", "rust/go-timezone-rs/LICENSE",
                 "rust/app/THIRD_PARTY_NOTICES.txt", "cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt")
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
