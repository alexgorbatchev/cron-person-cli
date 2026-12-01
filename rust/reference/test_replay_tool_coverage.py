"""Exercise replay tool coverage attribution without executing Go or Rust."""

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


COVERAGE = module("replay_tool_coverage_tested", "replay-tool-coverage.py")
WRAPPER = module("replay_tool_coverage_wrapper_tested", "replay-tool-coverage-rustc.py")


class ReplayToolCoverageContracts(unittest.TestCase):
    def test_coverage_uses_a_separate_artifact_identity_without_relocating_shared_dependencies(self):
        baseline = {"RUSTC_WRAPPER": "/ordinary/wrapper", "CARGO_TARGET_DIR": "/warm/target",
                    "CARGO_HOME": "/shared/downloads", "LLVM_PROFILE_FILE": "/old/profile"}
        environment = COVERAGE.instrumented_environment(baseline, Path("/source/tool"), Path("/owned/profiles"))
        self.assertNotIn("RUSTC_WRAPPER", environment)
        self.assertTrue(environment["RUSTC_WORKSPACE_WRAPPER"].endswith("/replay-tool-coverage-rustc.py"))
        self.assertEqual(environment["CARGO_TARGET_DIR"], baseline["CARGO_TARGET_DIR"])
        self.assertEqual(environment["CARGO_HOME"], baseline["CARGO_HOME"])
        self.assertEqual(environment["LLVM_PROFILE_FILE"], "/owned/profiles/%p-%m.profraw")
        self.assertEqual(baseline["LLVM_PROFILE_FILE"], "/old/profile")

    def test_compiler_wrapper_selects_only_actual_tool_sources_and_never_queries_or_build_scripts(self):
        args = ["/toolchain/rustc", "--crate-name", "rust_anything", "src/lib.rs"]
        env = {"CARGO_MANIFEST_DIR": "/source/tool", "REPLAY_TOOL_COVERAGE_SOURCE": "/source/tool"}
        self.assertEqual(WRAPPER.compiler_arguments(args, env), [*args, "-Cinstrument-coverage"])
        for query in ([args[0], "-vV"], [*args, "--print=cfg"], [*args, "--print", "file-names"],
                      [args[0], "--crate-name", "build_script_build", "build.rs"]):
            self.assertEqual(WRAPPER.compiler_arguments(query, env), query)
        for changes in ({"CARGO_MANIFEST_DIR": "/registry/dependency"},
                        {"REPLAY_TOOL_COVERAGE_SOURCE": ""}, {"CARGO_MANIFEST_DIR": ""}):
            self.assertEqual(WRAPPER.compiler_arguments(args, {**env, **changes}), args)

    def test_inventory_requires_every_submodule_and_rejects_symlinks(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in COVERAGE.SOURCES:
                path = root / name
                path.parent.mkdir(exist_ok=True, parents=True)
                path.write_text("fn production() {}\n")
            self.assertEqual(COVERAGE.source_inventory(root), [root / name for name in COVERAGE.SOURCES])
            ordinary = root / "src/source_attribution.rs"
            ordinary.unlink()
            with self.assertRaises(FileNotFoundError):
                COVERAGE.source_inventory(root)
            ordinary.write_text("fn production() {}\n")
            extra = root / "src/managed_go_reference/extra.rs"
            extra.write_text("fn omitted() {}\n")
            with self.assertRaisesRegex(ValueError, "inventory changed"):
                COVERAGE.source_inventory(root)
            extra.unlink()
            selected = root / COVERAGE.SOURCES[-1]
            selected.unlink()
            foreign = root / "foreign.rs"
            foreign.write_text("fn foreign() {}\n")
            try:
                selected.symlink_to(foreign)
            except OSError as error:
                self.skipTest(f"symlink fixture unavailable: {error}")
            with self.assertRaisesRegex(ValueError, "escapes its inventory"):
                COVERAGE.source_inventory(root)

    def test_actual_cargo_objects_are_preserved_and_missing_objects_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "Cargo.toml"
            binary = root / "tool-tests"
            binary.write_bytes(b"Cargo object attribution fixture only")
            event = {"reason": "compiler-artifact", "manifest_path": str(manifest),
                     "target": {"name": "rust_anything"}, "executable": str(binary)}
            data = json.dumps(event).encode()
            self.assertEqual(set(COVERAGE.executable_objects(data, manifest).values()), {binary})
            binary.unlink()
            with self.assertRaisesRegex(ValueError, "executable is absent"):
                COVERAGE.executable_objects(data, manifest)

    def test_failed_source_discovery_retains_a_failed_receipt_without_native_execution(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "source"
            source.mkdir()
            evidence = root / "evidence"
            with patch.object(COVERAGE.VERIFIER.Run, "command", side_effect=AssertionError("native execution forbidden")):
                result = COVERAGE.qualify(source, evidence)
            self.assertFalse(result["complete"])
            self.assertTrue(result["failures"])
            self.assertEqual(json.loads((evidence / "coverage-result.json").read_text()), result)


if __name__ == "__main__":
    unittest.main()
