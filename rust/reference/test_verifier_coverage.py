"""Test coverage attribution and failure retention without Go or Rust execution."""

import importlib.util
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import zipfile


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


COVERAGE = module("verifier_coverage_tested", "verifier-coverage.py")
WRAPPER = module("verifier_coverage_wrapper_tested", "verifier-coverage-rustc.py")
FIXTURES = module("verifier_coverage_accounting_fixtures", "test_application_coverage.py")


class VerifierCoverageContracts(unittest.TestCase):
    def test_instrument_only_both_real_manifests_and_never_build_scripts_or_queries(self):
        args = ["/toolchain/rustc", "--crate-name", "verify_release", "src/lib.rs"]
        for name in ("rust/verify-release-rs", "rust/go-timezone-rs", "rust/verify-release-rs/../go-timezone-rs"):
            env = {"CARGO_MANIFEST_DIR": str(WRAPPER.ROOT / name)}
            self.assertEqual(WRAPPER.compiler_arguments(args, env), [*args, "-Cinstrument-coverage"])
            for query in ([args[0], "-vV"], [*args, "--print=cfg"],
                          [*args, "--print", "file-names"],
                          [args[0], "--crate-name", "build_script_build", "build.rs"]):
                self.assertEqual(WRAPPER.compiler_arguments(query, env), query)
        for name in ("rust/app", "rust/verify-release-rs-extra", "/registry/go-timezone-rs"):
            self.assertEqual(WRAPPER.compiler_arguments(args,
                {"CARGO_MANIFEST_DIR": str(WRAPPER.ROOT / name)}), args)
        self.assertEqual(WRAPPER.compiler_arguments(args, {}), args)

    def test_real_inventory_keeps_entry_library_probe_and_all_shared_linux_source(self):
        sources, excluded = COVERAGE.source_inventory()
        names = {path.relative_to(COVERAGE.ROOT).as_posix() for path in sources}
        self.assertTrue({"rust/verify-release-rs/src/lib.rs", "rust/verify-release-rs/src/main.rs",
                         "rust/verify-release-rs/src/probe.rs", "rust/go-timezone-rs/src/lib.rs"} <= names)
        self.assertEqual({item["path"] for item in excluded}, set(COVERAGE.EXCLUSIONS))
        self.assertFalse(names & set(COVERAGE.EXCLUSIONS))
        for item in excluded:
            self.assertTrue(item["reason"])
            self.assertTrue(item["cfg_sources"])

    def test_exclusions_reject_changed_owners_and_source_inventory_rejects_links(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in COVERAGE.SOURCES:
                (root / name).mkdir(parents=True)
                (root / name / "lib.rs").write_text("fn production() {}\n")
            regression = root / "rust/verify-release-rs/src/config_yaml/merge_regressions.rs"
            regression.parent.mkdir()
            regression.write_text("fn regression() {}\n")
            (regression.parent.with_suffix(".rs")).write_text("mod merge_regressions;\n")
            with self.assertRaisesRegex(ValueError, "fresh module reachability audit"):
                COVERAGE.source_inventory(root)
            regression.unlink()
            foreign = root / "foreign.rs"
            foreign.write_text("fn foreign() {}\n")
            link = root / COVERAGE.SOURCES[0] / "hidden.rs"
            try:
                link.symlink_to(foreign)
            except OSError as error:
                self.skipTest(f"symlink fixture unavailable: {error}")
            with self.assertRaisesRegex(ValueError, "escapes its inventory"):
                COVERAGE.source_inventory(root)

    def test_object_identity_keeps_test_and_normal_objects_with_the_same_target_name(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifests = (root / "verifier/Cargo.toml", root / "timezone/Cargo.toml")
            rows = []
            expected = set()
            for index, manifest in enumerate(manifests):
                for mode in ("normal", "test"):
                    binary = root / f"{index}-{mode}"
                    binary.write_bytes(b"object identity fixture only")
                    expected.add(binary)
                    rows.append({"reason": "compiler-artifact", "manifest_path": str(manifest),
                                 "target": {"name": "same"}, "executable": str(binary)})
            rows.append({"reason": "compiler-artifact", "manifest_path": str(root / "foreign/Cargo.toml"),
                         "target": {"name": "same"}, "executable": str(root / "absent-foreign")})
            data = b"\n".join(json.dumps(row).encode() for row in rows)
            with patch.object(COVERAGE, "MANIFEST", manifests[0]), patch.object(COVERAGE, "TIMEZONE", manifests[1]):
                self.assertEqual(set(COVERAGE.executable_objects(data).values()), expected)
                next(iter(expected)).unlink()
                with self.assertRaisesRegex(ValueError, "object is absent"):
                    COVERAGE.executable_objects(data)

    def test_complete_llvm_mapping_cannot_hide_an_uncovered_package(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sources = [root / "rust/verify-release-rs/src/lib.rs", root / "rust/go-timezone-rs/src/lib.rs"]
            for source in sources:
                source.parent.mkdir(parents=True)
                source.write_text("fn production() {}\n" * 100)
            report, details = FIXTURES.llvm_fixture([(sources[0], 100, 100), (sources[1], 10, 0)])
            exporter = COVERAGE.Exporter(SimpleNamespace())
            with patch.object(COVERAGE.ACCOUNTING, "ROOT", root):
                summary = exporter.coverage_summary(report, details, sources)
                self.assertGreater(summary["groups"]["first_party"]["lines"]["percent"], 90)
                self.assertEqual(summary["groups"]["go-timezone-rs"]["functions"]["covered"], 0)
                with self.assertRaisesRegex(ValueError, "below 90"):
                    COVERAGE.LINUX.enforce(summary)
                report["data"][0]["files"].pop()
                with self.assertRaisesRegex(ValueError, "missing production mappings"):
                    exporter.coverage_summary(report, details, sources)

    def test_timezone_tests_run_offline_only_after_their_own_lockfile_is_fetched(self):
        with tempfile.TemporaryDirectory() as directory:
            commands = []

            def cargo(run, name, argv, timeout, env):
                manifest = argv[argv.index("--manifest-path") + 1]
                commands.append((argv[1], manifest, "--offline" in argv, (env or run.env)["CARGO_NET_OFFLINE"]))
                (run.state / (name + ".stdout.log")).write_text("")

            with patch.object(COVERAGE.VERIFIER, "native_target", return_value="linux/amd64"), \
                    patch.object(COVERAGE, "source_identity", return_value={}), \
                    patch.object(COVERAGE, "source_inventory", return_value=([], {})), \
                    patch.object(COVERAGE.VERIFIER, "qualify"), \
                    patch.object(COVERAGE.Exporter, "export"), \
                    patch.object(COVERAGE.ACCOUNTING, "retain_profiles"), \
                    patch.object(COVERAGE.VERIFIER.Run, "command", cargo):
                self.assertEqual(COVERAGE.qualify(Path(directory) / "evidence"), [])
            self.assertEqual(commands, [("fetch", COVERAGE.TIMEZONE, False, "false"),
                                        ("test", COVERAGE.TIMEZONE, True, "true")])

    def test_failed_cargo_retains_objects_and_does_not_lose_its_error_to_attribution(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "partial-object"
            binary.write_bytes(b"partial object fixture")

            def cargo(run, name, argv, timeout, env):
                row = {"reason": "compiler-artifact", "manifest_path": str(COVERAGE.MANIFEST),
                       "target": {"name": "partial"}, "executable": str(binary)}
                (run.state / (name + ".stdout.log")).write_text(json.dumps(row) + "\n")
                raise RuntimeError("actual Cargo fixture failure")

            with patch.object(COVERAGE.VERIFIER, "native_target", return_value="linux/amd64"):
                run = COVERAGE.CoverageRun(root / "evidence")
            with patch.object(COVERAGE.VERIFIER.Run, "command", cargo):
                with self.assertRaisesRegex(RuntimeError, "actual Cargo fixture failure"):
                    run.command("candidate-binaries", ["cargo", "build"])
                self.assertEqual(set(run.objects.values()), {binary})
                binary.unlink()
                with self.assertRaisesRegex(RuntimeError, "actual Cargo fixture failure"):
                    run.command("candidate-binaries", ["cargo", "build"])
            self.assertEqual(len(run.failures), 1)
            self.assertEqual(run.failures[0]["name"], "candidate-binaries-object-attribution")
            self.assertIn("object is absent", run.failures[0]["error"])

    def test_provided_runner_must_match_the_actual_evidence_and_target(self):
        run = SimpleNamespace(state=Path("/owned/evidence"), platform_target="linux/amd64")
        for evidence, target in ((Path("/different/evidence"), "linux/amd64"),
                                 (run.state, "windows/amd64")):
            with self.assertRaisesRegex(ValueError, "different evidence directory or target"):
                COVERAGE.VERIFIER.qualify(evidence, target=target, run=run)

    def test_failed_full_replay_still_exports_and_retains_every_profile_without_passing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            evidence = root / "evidence"
            observed = {}

            def full_replay(path, *, phase, target, run):
                self.assertEqual((path, phase, target), (evidence, "full", "linux/amd64"))
                self.assertIn("-coverage-rustc.py", run.env["RUSTC_WRAPPER"])
                profile = Path(run.env["LLVM_PROFILE_FILE"].replace("%p", "123"))
                profile.write_bytes(b"failed child profile fixture")
                observed.update(run=run, scratch=profile.parent)
                run.failures.append({"name": "fresh-go-native-replay", "error": "fixture replay failure"})
                return run.failures

            def export(exporter, scratch, objects, sources):
                self.assertEqual(scratch, observed["scratch"])
                self.assertEqual(sources, [])
                observed["exported"] = True

            with patch.object(COVERAGE, "ROOT", root), \
                 patch.object(COVERAGE.VERIFIER, "native_target", return_value="linux/amd64"), \
                 patch.object(COVERAGE, "source_identity", return_value={"fixture": "stable"}), \
                 patch.object(COVERAGE, "source_inventory", return_value=([], [])), \
                 patch.object(COVERAGE.VERIFIER, "qualify", side_effect=full_replay), \
                 patch.object(COVERAGE.CoverageRun, "check", return_value=b""), \
                 patch.object(COVERAGE.Exporter, "export", export):
                failures = COVERAGE.qualify(evidence)
            self.assertEqual(failures, [{"name": "fresh-go-native-replay", "error": "fixture replay failure"}])
            self.assertTrue(observed["exported"])
            self.assertFalse(observed["scratch"].exists())
            self.assertNotIn("verifier-coverage-rustc.py", observed["run"].env.get("RUSTC_WRAPPER", ""))
            result = json.loads((evidence / "coverage-result.json").read_text())
            self.assertFalse(result["complete"])
            with zipfile.ZipFile(evidence / "coverage-raw-profiles.zip") as archive:
                self.assertEqual(archive.read("123.profraw"), b"failed child profile fixture")


if __name__ == "__main__":
    unittest.main()
