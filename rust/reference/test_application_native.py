"""Controller accounting contracts; these do not establish native application parity."""
import importlib.util
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock


SPEC = importlib.util.spec_from_file_location(
    "application_native", Path(__file__).with_name("application-native.py"))
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)


class NativeControllerTests(unittest.TestCase):
    def test_requires_actual_executed_summary_and_rejects_failure(self):
        self.assertEqual(NATIVE.test_counts(b"test result: ok. 3 passed; 0 failed; 2 ignored;\n"),
                         {"passed": 3, "failed": 0, "ignored": 2})
        for output in (b"", b"running 3 tests\n",
                       b"test result: FAILED. 3 passed; 1 failed; 0 ignored;\n",
                       b"test result: ok. 0 passed; 0 failed; 10 ignored;\n"):
            with self.subTest(output=output), self.assertRaises(ValueError):
                NATIVE.test_counts(output)
        with self.assertRaises(ValueError):
            NATIVE.test_counts(b"test result: ok. 1 passed; 0 failed; 0 ignored;\n" * 2)
        selected = b"test result: ok. 1 passed; 0 failed; 0 ignored;\n"
        self.assertEqual(NATIVE.test_counts(selected, expected_passed=1)["passed"], 1)
        with self.assertRaisesRegex(ValueError, "expected 2 executed cases"):
            NATIVE.test_counts(selected, expected_passed=2)

    def test_only_explicit_empty_suites_can_have_zero_executed_cases(self):
        counts = NATIVE.test_counts(b"test result: ok. 0 passed; 0 failed; 0 ignored;\n", True)
        self.assertEqual(counts["passed"], 0)
        self.assertEqual(set(NATIVE.WINDOWS_EMPTY), {"history", "crontab", "app_cases"})
        for host in ("linux", "darwin"):
            self.assertEqual(NATIVE.suite_contract("app_cases", host), (None, None))
        self.assertIsNotNone(NATIVE.suite_contract("app_cases", "windows")[0])

    def test_windows_crontab_requires_all_three_real_cli_cases(self):
        empty, expected = NATIVE.suite_contract("crontab_windows", "windows")
        self.assertIsNone(empty)
        self.assertEqual(expected, 3)
        for passed in (0, 1, 2, 4):
            with self.subTest(passed=passed), self.assertRaises(ValueError):
                NATIVE.test_counts(
                    f"test result: ok. {passed} passed; 0 failed; 0 ignored;\n".encode(),
                    bool(empty), expected)
        self.assertEqual(NATIVE.test_counts(
            b"test result: ok. 3 passed; 0 failed; 0 ignored;\n",
            bool(empty), expected)["passed"], 3)
        for host in ("linux", "darwin"):
            self.assertIsNotNone(NATIVE.suite_contract("crontab_windows", host)[0])
            self.assertEqual(NATIVE.suite_contract("crontab", host), (None, None))

    def test_each_test_and_build_uses_the_selected_native_target_offline(self):
        for verb in ("build", "clippy", "test"):
            command = NATIVE.cargo(verb, "aarch64-unknown-linux-musl", "--all-targets")
            self.assertEqual(command[:2], ["cargo", verb])
            self.assertIn("--locked", command)
            self.assertIn("--offline", command)
            self.assertEqual(command[command.index("--target") + 1], "aarch64-unknown-linux-musl")
            shared = NATIVE.cargo(verb, "aarch64-unknown-linux-musl", "--lib",
                                  manifest="rust/go-timezone-rs/Cargo.toml")
            self.assertEqual(shared[shared.index("--manifest-path") + 1], "rust/go-timezone-rs/Cargo.toml")
            self.assertIn("--locked", shared)
            self.assertIn("--offline", shared)
            self.assertEqual(shared[shared.index("--target") + 1], "aarch64-unknown-linux-musl")

    def test_cross_and_migration_overrides_cannot_select_old_or_foreign_code(self):
        with tempfile.TemporaryDirectory(prefix="native-controller-contract-") as scratch:
            run = SimpleNamespace(state=Path(scratch), env={
                "GOOS": "windows", "GOARCH": "arm64", "CARGO_BUILD_TARGET": "other",
                "RUSTFLAGS": "unexpected", "CARGO_ENCODED_RUSTFLAGS": "unexpected",
                "RUST_ANYTHING_UNIT_EXEC": "original",
                "CRON_PERSON_BUILD_VERSION": "old",
                "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER": "old",
                "CARGO_TARGET_DIR": scratch,
            })
            reference = NATIVE.configure(run)
            self.assertNotIn("GOOS", run.env)
            self.assertNotIn("RUSTFLAGS", run.env)
            self.assertNotIn("RUST_ANYTHING_UNIT_EXEC", run.env)
            self.assertNotIn("CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER", run.env)
            self.assertEqual(run.env["CARGO_NET_OFFLINE"], "true")
            self.assertEqual(run.env["CRON_PERSON_TEST_GO_REFERENCE"], str(reference))
            missing = Path(run.env["CRON_PERSON_GO_REFERENCE"])
            self.assertEqual(missing, run.state / "absent-native-go-reference")
            self.assertFalse(missing.exists())
            self.assertNotEqual(missing, reference)
            for key in ("HISTORY_GO_REFERENCE", "EXECUTION_GO_REFERENCE", "ATTACHMENT_GO_REFERENCE"):
                self.assertNotIn(key, run.env)
            self.assertEqual(run.env["CARGO_TARGET_DIR"], str(Path(scratch).resolve()))

    def test_occupied_native_fallback_guard_is_rejected(self):
        with tempfile.TemporaryDirectory(prefix="native-controller-occupied-") as scratch:
            run = SimpleNamespace(state=Path(scratch), env={})
            (run.state / "absent-native-go-reference").write_bytes(b"occupied")
            with self.assertRaisesRegex(ValueError, "fallback guard path must be absent"):
                NATIVE.configure(run)

    def test_windows_oracle_is_an_external_executable_with_the_native_suffix(self):
        with tempfile.TemporaryDirectory(prefix="native-controller-windows-") as scratch:
            run = SimpleNamespace(state=Path(scratch), env={})
            with mock.patch.object(NATIVE, "os", SimpleNamespace(name="nt")):
                reference = NATIVE.configure(run)
            self.assertEqual(reference, NATIVE.ROOT / "bin/cron-person-go-reference.exe")
            self.assertEqual(run.env["CRON_PERSON_TEST_GO_REFERENCE"], str(reference))
            self.assertNotEqual(run.env["CRON_PERSON_GO_REFERENCE"], str(reference))

    def test_cross_go_identity_is_rejected_after_native_rust_identity(self):
        run = SimpleNamespace(command=mock.Mock(return_value=b"linux amd64 windows arm64"))
        target = NATIVE.RELEASE.RELEASE.target_for("linux/amd64")
        with mock.patch.object(NATIVE.RELEASE, "identity", return_value={"native": True}):
            with self.assertRaisesRegex(ValueError, "Go host/build identity"):
                NATIVE.native_identity(run, target)

    def test_failed_identity_stops_builds_and_retains_an_incomplete_receipt(self):
        with tempfile.TemporaryDirectory(prefix="native-controller-rejection-") as scratch:
            run = NATIVE.RELEASE.Run(Path(scratch) / "evidence")
            run.command = mock.Mock(return_value=b"0123456789abcdef0123456789abcdef01234567")
            with mock.patch.object(NATIVE.RELEASE, "Run", return_value=run), mock.patch.object(
                    NATIVE, "source_snapshot", return_value={"input": "sha256"}), mock.patch.object(
                    NATIVE, "native_identity", side_effect=ValueError("foreign compiler")):
                failures = NATIVE.qualify(run.state, "linux/amd64")
            self.assertEqual(failures, [{"name": "qualification", "error": "foreign compiler"}])
            self.assertEqual([call.args[0] for call in run.command.call_args_list], ["revision"])
            receipt = json.loads((run.reports / "application-native-result.json").read_text())
            self.assertFalse(receipt["complete"])
            self.assertEqual(receipt["tests"], {})
            self.assertEqual(receipt["failures"], failures)

    def test_windows_identity_uses_the_actual_uppercase_environment(self):
        with tempfile.TemporaryDirectory(prefix="windows-shell-identity-contract-") as scratch:
            powershell = Path(scratch) / "System32/WindowsPowerShell/v1.0/powershell.exe"
            powershell.parent.mkdir(parents=True)
            powershell.write_bytes(b"controller identity fixture; never executed")
            observed = {"Path": str(powershell), "Version": "5.1", "Is64BitProcess": True}
            run = SimpleNamespace(env={"SYSTEMROOT": scratch}, command=mock.Mock(side_effect=[
                b"windows amd64 windows amd64", json.dumps(observed).encode(),
            ]))
            with mock.patch.object(NATIVE.RELEASE, "identity", return_value={"native": True}):
                result = NATIVE.native_identity(
                    run, NATIVE.RELEASE.RELEASE.target_for("windows/amd64"))
            self.assertEqual(result["powershell"]["Path"], str(powershell))
            self.assertEqual(result["powershell"]["sha256"], NATIVE.RELEASE.digest(powershell))


if __name__ == "__main__":
    unittest.main()
