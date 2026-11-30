"""Hermetic build-input contracts; no Go/Rust executable runs here."""
import copy
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location("history_build", Path(__file__).with_name("history-build.py"))
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)
PUBLIC_MANIFEST = BUILD.MANIFEST


class BuildIdentityTests(unittest.TestCase):
    def setUp(self):
        self.fixture = tempfile.TemporaryDirectory(prefix="history-build-contract-")
        self.addCleanup(self.fixture.cleanup)
        self.root = Path(self.fixture.name)
        self.expected = BUILD.expected_identity()
        for name in BUILD.SOURCES:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(name.encode())
        self.expected["sources"] = {name: BUILD.digest(self.root / name) for name in BUILD.SOURCES}
        self.manifest = self.root / "identity.json"
        self.manifest.write_text(json.dumps(self.expected))
        patcher = mock.patch.object(BUILD, "MANIFEST", self.manifest)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.captured = {"GOROOT": str(self.root), "GOVERSION": "go1.26.11", "GOFLAGS": "",
                         "GOENV": "off", "GOTOOLCHAIN": "local", "GOEXPERIMENT": ""}
        self.environment = {"GOROOT": "stale", "GOTOOLCHAIN": "local"}

    def capture(self):
        command = mock.Mock(return_value=json.dumps(self.captured).encode())
        identity = BUILD.capture(command, self.environment)
        command.assert_called_once_with(BUILD.CAPTURE_NAME, list(BUILD.CAPTURE_ARGV))
        return identity

    def test_public_contract_pins_module_version_and_exact_nine_inputs(self):
        with mock.patch.object(BUILD, "MANIFEST", PUBLIC_MANIFEST):
            expected = BUILD.expected_identity()
        self.assertEqual(expected["go_version"], "go1.26.11")
        self.assertEqual(set(expected["sources"]), set(BUILD.SOURCES))
        self.assertEqual(len(expected["sources"]), 9)
        library = (BUILD.ROOT / "rust/go-timezone-rs/src/lib.rs").read_text()
        self.assertIn(f'pub const REFERENCE_GO_VERSION: &str = "{expected["go_version"]}";', library)

    def test_actual_reference_root_replaces_inherited_value_and_records_source_bytes(self):
        archive = self.root / "lib/time/zoneinfo.zip"
        archive.parent.mkdir(parents=True)
        archive.write_bytes(b"actual installed archive fixture")
        identity = self.capture()
        self.assertEqual(self.environment["GOROOT"], str(self.root))
        self.assertEqual(identity["installed_goroot"], str(self.root))
        self.assertEqual(identity["compiled_goroot"], str(self.root))
        self.assertEqual(identity["sources"], self.expected["sources"])
        self.assertEqual(identity["zoneinfo_zip_sha256"], BUILD.digest(archive))
        archive.unlink()
        self.assertIsNone(self.capture()["zoneinfo_zip_sha256"])
        (self.root / BUILD.SOURCES[0]).unlink()
        self.environment["GOROOT"] = "unchanged"
        with self.assertRaises(FileNotFoundError):
            self.capture()
        self.assertEqual(self.environment["GOROOT"], "unchanged")

    def test_missing_or_invalid_reference_environment_fails_without_mutation(self):
        original = dict(self.captured)
        for root in (None, "", 42, "nonexistent-reference-source-root"):
            self.captured = dict(original, GOROOT=root)
            with self.subTest(root=root), self.assertRaises(ValueError):
                self.capture()
            self.assertEqual(self.environment, {"GOROOT": "stale", "GOTOOLCHAIN": "local"})
        for value in ({}, [], dict(original, GOFLAGS=None), {k: v for k, v in original.items() if k != "GOENV"}):
            self.captured = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.capture()

    def test_wrong_local_launcher_fails_before_source_reads(self):
        self.captured["GOVERSION"] = "go1.26.2"
        self.captured["GOROOT"] = "/unavailable-launcher-root"
        with mock.patch.object(BUILD, "digest") as digest:
            with self.assertRaisesRegex(ValueError, "requires go1.26.11; local launcher reported 'go1.26.2'"):
                self.capture()
        digest.assert_not_called()
        self.assertEqual(self.environment["GOROOT"], "stale")

    def test_effective_flags_including_persisted_settings_fail_before_export(self):
        self.assertNotIn("GOFLAGS", self.environment)
        for key, flag in (("GOFLAGS", "-trimpath"), ("GOFLAGS", "-ldflags=-X=runtime.defaultGOROOT=/other"),
                          ("GOFLAGS", "-tags=timetzdata"), ("GOFLAGS", " "), ("GOEXPERIMENT", "rangefunc")):
            self.captured[key] = flag
            with self.subTest(key=key, flag=flag), self.assertRaisesRegex(ValueError, "unsupported effective " + key):
                self.capture()
            self.assertEqual(self.environment["GOROOT"], "stale")
            self.captured[key] = ""

    def test_capture_never_attempts_automatic_toolchain_selection(self):
        command = mock.Mock()
        for mode in (None, "auto", "go1.26.11+auto"):
            environment = {"GOROOT": "unchanged", "GOTOOLCHAIN": mode}
            with self.subTest(mode=mode), self.assertRaisesRegex(ValueError, "compiler fetching is disabled"):
                BUILD.capture(command, environment)
            self.assertEqual(environment["GOROOT"], "unchanged")
        command.assert_not_called()
        self.captured["GOTOOLCHAIN"] = "auto"
        with self.assertRaisesRegex(ValueError, "compiler fetching is disabled"):
            self.capture()

    def test_each_reviewed_source_is_mandatory_and_byte_exact(self):
        for name in BUILD.SOURCES:
            path = self.root / name
            original = path.read_bytes()
            path.write_bytes(original + b"modified")
            try:
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "source hashes differ"):
                    self.capture()
                self.assertEqual(self.environment["GOROOT"], "stale")
            finally:
                path.write_bytes(original)

    def test_foreign_roots_and_optional_host_archive_need_not_match(self):
        identity = self.capture()
        for root, archive in (("/foreign/host/go", None), (r"C:\host\Go", "a" * 64)):
            foreign = dict(identity, installed_goroot=root, compiled_goroot=root,
                           GOENV="foreign-config", zoneinfo_zip_sha256=archive)
            self.assertIs(BUILD.validate_identity(foreign), foreign)

    def test_receipt_schema_rejects_omitted_malformed_and_unsupported_identity(self):
        identity = self.capture()
        variants = [None, {}, [], {k: v for k, v in identity.items() if k != "GOFLAGS"}]
        for key, value in (("schema", True), ("schema", 1), ("GOENV", None), ("GOVERSION", "go1.26.2"),
                           ("GOFLAGS", "-trimpath"), ("GOEXPERIMENT", "rangefunc"), ("GOTOOLCHAIN", "auto"),
                           ("installed_goroot", "relative/go"), ("compiled_goroot", ""),
                           ("sources", {}), ("shared_sources", {}), ("zoneinfo_zip_sha256", "invalid")):
            variants.append(dict(identity, **{key: value}))
        for value in variants:
            with self.subTest(value=value), self.assertRaises(ValueError):
                BUILD.validate_identity(value)

    def test_public_manifest_schema_and_module_pin_fail_closed(self):
        variants = [None, {}, dict(self.expected, schema=True), dict(self.expected, go_version="go1.26.2"),
                    dict(self.expected, sources={}), dict(self.expected, unknown=True)]
        altered = copy.deepcopy(self.expected)
        altered["sources"][BUILD.SOURCES[0]] = "bad-hash"
        variants.append(altered)
        for value in variants:
            self.manifest.write_text(json.dumps(value))
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.capture()
            self.assertEqual(self.environment["GOROOT"], "stale")

    def test_shared_source_inventory_rejects_stale_proofs_and_escaping_sources(self):
        identity = self.capture()
        inventory = BUILD.shared_source_identity()
        self.assertEqual(identity["shared_sources"], inventory)
        self.assertTrue(any(name.endswith("/unix.rs") for name in inventory))
        self.assertTrue(any(name.endswith("/windows.rs") for name in inventory))
        for name in inventory:
            changed = copy.deepcopy(identity)
            changed["shared_sources"][name] = "0" * 64
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "shared source identity differs"):
                BUILD.validate_identity(changed)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            crate = root / "rust/go-timezone-rs"
            (crate / "src").mkdir(parents=True)
            for name in ("Cargo.toml", "Cargo.lock", "build.rs", "LICENSE", "NOTICES.md", "src/lib.rs", "src/new.rs"):
                (crate / name).write_bytes(name.encode())
            self.assertEqual(len(BUILD.shared_source_identity(root)), 7)
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaisesRegex(ValueError, "contains a symlink"):
                    BUILD.shared_source_identity(root)

    def test_all_five_controllers_capture_the_shared_build_identity(self):
        for name in ("application-native.py", "application-qualification.py", "application-coverage.py",
                     "daemon-qualification.py", "release-qualification.py"):
            with self.subTest(controller=name):
                self.assertIn("HISTORY.capture(", Path(__file__).with_name(name).read_text())

    def test_oracle_requires_actual_built_bytes_and_preserves_failure(self):
        environment, calls = {}, []

        def command(name, argv, **kwargs):
            calls.append((name, argv))
            if name.startswith("build-"):
                Path(argv[argv.index("-o") + 1]).write_bytes(b"fresh oracle fixture")
            return b"go build info fixture"

        identity = BUILD.oracle(command, environment, self.root / "oracle")
        self.assertEqual(identity["sha256"], BUILD.digest(Path(identity["path"])))
        self.assertEqual(environment["HISTORY_TIMEZONE_GO_REFERENCE"], identity["path"])
        self.assertEqual(calls[1][1], ["go", "test", "./rust/reference/history-timezone"])
        with self.assertRaisesRegex(RuntimeError, "actual build failed"):
            BUILD.oracle(mock.Mock(side_effect=RuntimeError("actual build failed")), {}, self.root)


if __name__ == "__main__":
    unittest.main()
