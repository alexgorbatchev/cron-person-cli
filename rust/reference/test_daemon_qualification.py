"""Hermetic controller contracts. These tests never claim real daemon acceptance."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("daemon_qualification", Path(__file__).with_name("daemon-qualification.py"))
DAEMON = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DAEMON)


class DaemonControllerContracts(unittest.TestCase):
    def test_image_cache_requires_current_source_attribution_and_avoids_reinstall(self):
        calls = []
        expected = DAEMON.digest(DAEMON.ROOT / "testdata/daemon/Dockerfile")
        class Run:
            def command(self, name, argv, **_kwargs):
                calls.append(argv)
                return (expected + "\n").encode() if name == "cached-debian-image-source" else b"image-id\n"
        DAEMON.prepare_image(Run())
        self.assertFalse(any("build" in argv for argv in calls))
        self.assertIn(DAEMON.IMAGE_SOURCE, calls[1][-2])

    def test_missing_image_builds_existing_dockerfile_and_stale_source_fails(self):
        calls = []
        class Empty:
            def command(self, _name, argv, **_kwargs):
                calls.append(argv)
                return b""
        DAEMON.prepare_image(Empty())
        self.assertTrue(any(argv[:2] == ["docker", "build"] and argv[-1] == "testdata/daemon" for argv in calls))
        class Stale:
            def command(self, _name, _argv, **_kwargs):
                return b"wrong-source\n"
        with self.assertRaisesRegex(RuntimeError, "not attributed"):
            DAEMON.prepare_image(Stale())

    def test_both_versions_are_real_compile_inputs_with_locked_offline_rust(self):
        for _, version in DAEMON.VERSIONS:
            go, environment = DAEMON.build_plan("go", version, Path("owned-output"))
            self.assertIn("-X main.version=" + version, go)
            self.assertEqual(environment, {"CGO_ENABLED": "0"})
            rust, environment = DAEMON.build_plan("rust", version, Path("owned-output"))
            self.assertEqual(environment, {"CRON_PERSON_BUILD_VERSION": version})
            self.assertIn("--locked", rust)
            self.assertIn("--offline", rust)
            self.assertNotIn("--no-verify", rust)
        with self.assertRaises(ValueError):
            DAEMON.build_plan("unrecognized", "0.0.0", Path("owned-output"))

    def test_missing_duplicate_reordered_or_unaccepted_stages_fail(self):
        rows = [{"stage": name, "accepted": True, "seconds": 0.25} for name in DAEMON.STAGES]
        with tempfile.TemporaryDirectory(prefix="daemon-controller-stages-") as temporary:
            path = Path(temporary) / "stages.jsonl"
            for values in (rows[:-1], rows + [rows[-1]], list(reversed(rows)),
                           [dict(row, accepted=False) for row in rows],
                           [dict(row, seconds=-1) for row in rows]):
                path.write_text("".join(json.dumps(row) + "\n" for row in values), encoding="utf-8")
                with self.assertRaises(ValueError):
                    DAEMON.check_stages(path)
            path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
            self.assertEqual(DAEMON.check_stages(path), rows)

    def test_missing_stage_receipt_cannot_pass(self):
        with tempfile.TemporaryDirectory(prefix="daemon-controller-missing-") as temporary:
            with self.assertRaises(FileNotFoundError):
                DAEMON.check_stages(Path(temporary) / "absent")

    def test_cleanup_recovery_uses_persisted_owner_and_missing_identity_is_inert(self):
        with tempfile.TemporaryDirectory(prefix="daemon-controller-recovery-") as temporary:
            evidence = Path(temporary)
            with patch.object(DAEMON.NATIVE, "Run") as run, patch.object(DAEMON, "cleanup_containers") as cleanup:
                DAEMON.cleanup_evidence(evidence)
                run.assert_not_called()
                cleanup.assert_not_called()
                (evidence / "source-identity.json").write_text(json.dumps({"owner": "daemon-recorded"}), encoding="utf-8")
                DAEMON.cleanup_evidence(evidence)
                cleanup.assert_called_once_with(run.return_value, "daemon-recorded")

    def test_cleanup_removes_only_verified_ids_with_exact_invocation_label(self):
        identifier = "a" * 64
        calls = []
        class Run:
            def command(self, name, argv, **_kwargs):
                calls.append((name, argv))
                return (identifier + "\n").encode() if name.endswith("before") else b""
        DAEMON.cleanup_containers(Run(), "daemon-owner")
        self.assertEqual(calls[0][1][-2:], ["--filter", "label=org.cronperson.daemon-run=daemon-owner"])
        self.assertEqual(calls[1][1], ["docker", "rm", "--force", "--volumes", identifier])
        self.assertEqual(calls[2][0], "cleanup-owned-containers-after")

    def test_malformed_ids_and_owners_never_reach_remove(self):
        calls = []
        class Run:
            def command(self, name, argv, **_kwargs):
                calls.append(argv)
                return b"--all\n"
        with self.assertRaises(ValueError):
            DAEMON.cleanup_containers(Run(), "daemon-owner")
        self.assertEqual(len(calls), 1)
        with self.assertRaises(ValueError):
            DAEMON.cleanup_containers(Run(), "")
        self.assertEqual(len(calls), 1)

    def test_surviving_container_is_an_acceptance_failure(self):
        class Run:
            def command(self, _name, _argv, **_kwargs):
                return ("b" * 64 + "\n").encode()
        with self.assertRaisesRegex(RuntimeError, "survived"):
            DAEMON.cleanup_containers(Run(), "daemon-owner")


if __name__ == "__main__":
    unittest.main()
