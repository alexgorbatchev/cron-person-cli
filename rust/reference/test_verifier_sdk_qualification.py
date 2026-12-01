"""Bounded SDK controller contracts; these tests never execute Go or Rust."""
import copy
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
from types import SimpleNamespace
import unittest
from unittest.mock import patch


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


SDK = module("verifier_sdk_tested", "verifier-sdk-qualification.py")
FIXTURE = SDK.FIXTURE


class VerifierSDKContracts(unittest.TestCase):
    def test_complete_frozen_inputs_are_preserved_with_separate_adapter_error(self):
        corpus = SDK.cases()
        original = copy.deepcopy(corpus)
        supplied = SDK.input_rows(corpus)
        self.assertEqual(len(corpus), 580)
        self.assertEqual(len(supplied), 581)
        self.assertEqual([json.loads(row["args"][0]) for row in supplied[:-1]], original)
        self.assertEqual(supplied[-1], {"fn": "Scenario", "args": [""]})
        self.assertEqual(corpus, original)
        self.assertTrue(all(row["fn"] == "Scenario" for row in supplied))

    def test_manifest_keeps_generator_bindings_and_exact_probe_pins(self):
        generated = '[package]\nname = "verifier-sdk-rs"\nversion = "0.1.0"\n[lib]\ncrate-type = ["cdylib", "rlib"]\n[dependencies]\nserde_json = "1"\n[profile.release]\nlto = true\n'
        production = (SDK.CRATE / "Cargo.toml").read_text()
        result = SDK.configure_manifest(generated, production, SDK.CRATE)
        parsed = tomllib.loads(result)
        qualified = tomllib.loads(production)
        self.assertEqual(parsed["lib"], tomllib.loads(generated)["lib"])
        self.assertEqual(parsed["profile"], tomllib.loads(generated)["profile"])
        for name in ("base64", "serde", "serde_json", "tempfile"):
            self.assertEqual(parsed["dependencies"][name], qualified["dependencies"][name])
        self.assertEqual(parsed["dev-dependencies"]["cron-person-verify-release"], {
            "path": str(SDK.CRATE), "default-features": False, "features": ["characterization"]})
        with self.assertRaises(ValueError):
            SDK.configure_manifest(result, production, SDK.CRATE)
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            SDK.configure_manifest(generated, production + '\nserde_json = "other"\n', SDK.CRATE)

    def artifact(self, directory):
        manifest = directory / "Cargo.toml"
        binary = directory / "probe"
        binary.write_bytes(b"non-executable Cargo attribution fixture")
        event = {"reason": "compiler-artifact", "manifest_path": str(manifest),
                 "target": {"name": "verifier-sdk-native", "kind": ["example"]},
                 "executable": str(binary)}
        return manifest, binary, event

    def test_example_requires_actual_unique_manifest_and_target_attribution(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest, binary, event = self.artifact(Path(temporary))
            encoded = json.dumps(event).encode()
            self.assertEqual(SDK.attributed_example(encoded, manifest), binary)
            for changed in ({"manifest_path": str(manifest.with_name("foreign.toml"))},
                            {"target": {"name": "verifier-sdk-native", "kind": ["bin"]}},
                            {"executable": binary.name}):
                with self.assertRaises((ValueError, FileNotFoundError)):
                    SDK.attributed_example(json.dumps({**event, **changed}).encode(), manifest)
            for output in (b"", encoded + b"\n" + encoded):
                with self.assertRaisesRegex(ValueError, "exactly one"):
                    SDK.attributed_example(output, manifest)
            binary.unlink()
            with self.assertRaises(FileNotFoundError):
                SDK.attributed_example(encoded, manifest)

    def test_example_rejects_symlink_even_when_its_target_exists(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest, binary, event = self.artifact(Path(temporary))
            link = binary.with_name("linked-probe")
            link.symlink_to(binary)
            event["executable"] = str(link)
            with self.assertRaisesRegex(ValueError, "attribution"):
                SDK.attributed_example(json.dumps(event).encode(), manifest)

    def original_packages(self, root):
        packages = []
        for imported, (names, _) in SDK.DEPENDENCIES.items():
            directory = root / imported
            directory.mkdir(parents=True)
            for name in names:
                (directory / name).write_text("package fixture\n// selected original source\n")
            package = {"ImportPath": imported, "Dir": str(directory), "GoFiles": list(names)}
            if imported == "gopkg.in/yaml.v3":
                package["Module"] = {"Path": imported, "Version": "v3.0.1",
                                     "Sum": "h1:fxVm/GzAzEWqLHuvctI91KS9hhNmmWOoWu0XTYJS7CA="}
            else:
                package["Standard"] = True
            packages.append(package)
        return packages

    def test_attribution_binds_each_actual_selected_owner_file_and_fingerprint(self):
        with tempfile.TemporaryDirectory() as temporary:
            packages = self.original_packages(Path(temporary))
            inventory = SDK.source_inventory(packages, "go1.26.11")
            self.assertEqual(inventory["schema"], "rust-anything/source-attribution@3")
            self.assertEqual(inventory["reference"]["probe"]["adapter_source"],
                             "rust/verify-release-rs/reference/adapter.go.txt")
            expected = sum(len(names) for names, _ in SDK.DEPENDENCIES.values())
            self.assertEqual(len(inventory["dependencies"]), expected)
            for selected in inventory["dependencies"]:
                package = next(row for row in packages if row["ImportPath"] == selected["import"])
                self.assertEqual(selected["fingerprint"], SDK.MANAGED.source_fingerprint(
                    Path(package["Dir"]) / selected["file"]))
                self.assertEqual(selected["adapter_exports"], ["Scenario"])
                self.assertTrue(selected["rationale"])
                self.assertEqual(selected["targets"], [{"goos": "linux", "goarch": "amd64"}])
            yaml = next(row for row in packages if "Module" in row)
            yaml["Module"]["Sum"] = "different"
            with self.assertRaisesRegex(ValueError, "owner differs"):
                SDK.source_inventory(packages, "go1.26.11")

    def test_attribution_refuses_inactive_or_symlinked_originals(self):
        with tempfile.TemporaryDirectory() as temporary:
            packages = self.original_packages(Path(temporary))
            removed = packages[0]["GoFiles"].pop()
            with self.assertRaisesRegex(ValueError, "inactive"):
                SDK.source_inventory(packages, "go1.26.11")
            packages[0]["GoFiles"].append(removed)
            selected = Path(packages[0]["Dir"]) / removed
            original = selected.read_bytes()
            selected.unlink()
            other = selected.with_name("foreign.go")
            other.write_bytes(original)
            selected.symlink_to(other)
            with self.assertRaisesRegex(ValueError, "ordinary selected file"):
                SDK.source_inventory(packages, "go1.26.11")

    def approved_observation(self):
        case = FIXTURE.REPLAY.unordered_fixture()
        messages = ["missing asset checksums.txt"] + [
            f"missing asset demo{version}_{host}_{arch}.tar.gz"
            for version in ("", "_" + FIXTURE.REPLAY.VERSION)
            for host in ("linux", "darwin") for arch in ("amd64", "arm64")]
        return case, {"id": case["id"], "reply": {"error": "\n".join(messages),
                     "stdout": "", "value": None}, "requests": []}

    def test_canonicalization_only_permits_the_exact_approved_message_multiset(self):
        case, observed = self.approved_observation()
        original = copy.deepcopy(observed)
        first = FIXTURE.canonical_observation(case, observed)
        self.assertEqual(observed, original)
        changed = copy.deepcopy(observed)
        changed["reply"]["error"] = "\n".join(reversed(changed["reply"]["error"].split("\n")))
        self.assertEqual(FIXTURE.canonical_observation(case, changed), first)
        for error in (observed["reply"]["error"] + "\nmissing asset checksums.txt", "missing asset checksums.txt"):
            changed["reply"]["error"] = error
            with self.assertRaisesRegex(ValueError, "exact approved"):
                FIXTURE.canonical_observation(case, changed)

    def test_other_inputs_and_reply_fields_never_receive_the_order_exception(self):
        case, observed = self.approved_observation()
        case = {**case, "input": {**case["input"], "sdk_changed": True}}
        first = FIXTURE.canonical_observation(case, observed)
        changed = copy.deepcopy(observed)
        changed["reply"]["error"] = "\n".join(reversed(changed["reply"]["error"].split("\n")))
        self.assertNotEqual(first, FIXTURE.canonical_observation(case, changed))
        exact = FIXTURE.REPLAY.unordered_fixture()
        changed = copy.deepcopy(observed)
        changed["requests"] = [{"unexpected": True}]
        self.assertNotEqual(FIXTURE.canonical_observation(exact, observed),
                            FIXTURE.canonical_observation(exact, changed))

    def fixture_environment(self, root):
        binary = root / "native-probe"
        binary.write_bytes(b"not executable; controller contract fixture")
        evidence = root / "evidence"
        evidence.mkdir()
        return binary, evidence, {"VERIFIER_SDK_RUST_PROBE": str(binary),
            "VERIFIER_SDK_RUST_PROBE_SHA256": SDK.VERIFIER.digest(binary),
            "VERIFIER_SDK_EVIDENCE": str(evidence)}

    def test_raw_observation_survives_rejected_canonicalization(self):
        with tempfile.TemporaryDirectory() as temporary:
            _, evidence, environment = self.fixture_environment(Path(temporary))
            case, observed = self.approved_observation()
            observed["reply"]["error"] = "wrong actual diagnostic"
            with patch.dict(os.environ, environment), patch.object(FIXTURE.REPLAY, "invoke", return_value=[observed]):
                with self.assertRaisesRegex(ValueError, "exact approved"):
                    FIXTURE.observe(case, "rust")
            retained = list(evidence.glob("rust-*/observation.json"))
            self.assertEqual(len(retained), 1)
            self.assertEqual(json.loads(retained[0].read_text()), observed)

    def test_fixture_rejects_hash_change_and_incomplete_observation(self):
        with tempfile.TemporaryDirectory() as temporary:
            binary, _, environment = self.fixture_environment(Path(temporary))
            case = {"id": "hash-test", "input": {"op": "quote"}}
            with patch.dict(os.environ, environment), patch.object(FIXTURE.REPLAY, "invoke", return_value=[]):
                with self.assertRaisesRegex(ValueError, "incomplete"):
                    FIXTURE.observe(case, "rust")
            def mutate(*_args, **_kwargs):
                binary.write_bytes(b"mutated during observation")
                return [{"id": case["id"], "reply": {"error": ""}}]
            with patch.dict(os.environ, environment), patch.object(FIXTURE.REPLAY, "invoke", side_effect=mutate):
                with self.assertRaisesRegex(ValueError, "changed during"):
                    FIXTURE.observe(case, "rust")
            with patch.dict(os.environ, environment), patch.object(FIXTURE.REPLAY, "invoke") as invoke:
                with self.assertRaisesRegex(ValueError, "changed after Cargo"):
                    FIXTURE.observe(case, "rust")
                invoke.assert_not_called()

    def test_failed_recording_retains_partial_cases_and_provenance(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            evidence, stage = root / "evidence", root / "stage"
            evidence.mkdir()
            stage.mkdir()
            qualification = object.__new__(SDK.Qualification)
            qualification.run = SimpleNamespace(state=evidence)
            qualification.tool = Path("/unexecuted/tool")
            def fail(*_args, **_kwargs):
                (stage / "cases.jsonl").write_bytes(b'partial actual recording\n')
                (stage / "recorded-from.json").write_bytes(b'{"partial":true}\n')
                raise subprocess.TimeoutExpired("fixture", 1, output=b"partial stdout", stderr=b"partial stderr")
            qualification.command = fail
            with self.assertRaises(subprocess.TimeoutExpired):
                qualification.record_inputs(stage, [], "failed", root / "inputs")
            self.assertEqual((evidence / "failed-cases.jsonl").read_bytes(), b"partial actual recording\n")
            self.assertEqual((evidence / "failed-recorded-from.json").read_bytes(), b'{"partial":true}\n')
            self.assertFalse(json.loads((evidence / "failed-status.json").read_text())["completed"])

    def test_ordinary_control_overrides_disabled_cgo_and_requires_linked_confirmation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            evidence = root / "evidence"
            evidence.mkdir()
            qualification = object.__new__(SDK.Qualification)
            qualification.run = SimpleNamespace(state=evidence, env={"CGO_ENABLED": "0"})
            runs = []
            def new_run(state, _target):
                state.mkdir()
                run = SimpleNamespace(state=state, env={}, command=lambda *_args: b'{"CGO_ENABLED":"1"}')
                runs.append(run)
                return run
            def build(_directory, *, run, fresh):
                self.assertEqual(run.env["CGO_ENABLED"], "1")
                self.assertTrue(fresh)
                return {"receipt": {"buildinfo": "\tbuild\tCGO_ENABLED=1\n"},
                        "environment": run.env, "binary": "unexecuted native fixture"}
            with patch.object(SDK.VERIFIER, "Run", side_effect=new_run), patch.object(SDK.REPLAY, "build_go", side_effect=build):
                self.assertEqual(qualification.ordinary(root, [], []), [])
            receipt = json.loads((evidence / "ordinary-go.json").read_text())
            self.assertEqual(receipt["effective_environment"], {"CGO_ENABLED": "1"})
            self.assertTrue(receipt["force_rebuild"])
            self.assertEqual(len(runs), 1)

    def test_actual_ordinary_builder_uses_retaining_run_and_forced_rebuild(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            commands = []
            def command(name, argv, **_kwargs):
                commands.append((name, argv))
                if name == "build-go-reference":
                    Path(argv[argv.index("-o") + 1]).write_bytes(b"unexecuted compiler-output fixture")
                return b"fixture compiler response"
            run = SimpleNamespace(state=root, env={"CGO_ENABLED": "1"}, command=command)
            with patch.object(SDK.REPLAY.HISTORY, "capture", return_value={"fixture": True}) as capture:
                build = SDK.REPLAY.build_go(root, run=run, fresh=True)
            capture.assert_called_once_with(command, run.env)
            self.assertEqual(commands[0][0], "build-go-reference")
            self.assertEqual(commands[0][1][:3], ["go", "build", "-a"])
            self.assertEqual(build["environment"], {"CGO_ENABLED": "1"})
            self.assertIn(b"func originalMain() {", (root / "main.go").read_bytes())
            self.assertEqual((root / "adapter.go").read_bytes(),
                             (SDK.CRATE / "reference/adapter.go.txt").read_bytes())

    def test_ordinary_control_rejects_disabled_cgo_and_missing_linked_proof(self):
        for effective, buildinfo, message in (("0", "", "effective CGO"),
                                               ("1", "\tbuild\tCGO_ENABLED=0\n", "linked build")):
            with self.subTest(effective=effective), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                qualification = object.__new__(SDK.Qualification)
                qualification.run = SimpleNamespace(state=root, env={})
                run = SimpleNamespace(state=root, command=lambda *_args: json.dumps({"CGO_ENABLED": effective}).encode())
                build = {"receipt": {"buildinfo": buildinfo}}
                with patch.object(SDK.VERIFIER, "Run", return_value=run), patch.object(SDK.REPLAY, "build_go", return_value=build):
                    with self.assertRaisesRegex(ValueError, message):
                        qualification.ordinary(root, [], [])

    def benchmark_fixture(self, root):
        stage, evidence = root / "stage", root / "evidence"
        (stage / ".rust-anything").mkdir(parents=True)
        (stage / "go").mkdir()
        (stage / "go/verifiersdk.go").write_text(
            "var stack [256]byte\nC.rust_anything_t_Scenario()\nif status == 2 {\n"
            "buf = make([]byte, int(n))\nC.rust_anything_t_Scenario()\n}\n"
            "return string(buf[:n]), nil\n")
        evidence.mkdir()
        case = {"id": "actual-transport", "input": {"op": "quote"}}
        observation = {"id": case["id"], "reply": {"error": "", "value": "actual bytes"}}
        canonical = FIXTURE.canonical_observation(case, observation)
        for kind in ("go", "rust"):
            for attempt in range(2):
                directory = evidence / f"{kind}-{attempt}"
                directory.mkdir()
                for name, value in (("case.json", case), ("observation.json", observation)):
                    (directory / name).write_text(json.dumps(value))
                (directory / "canonical.json").write_text(canonical + "\n")
        for name, ns in (("original", 200), ("rust", 400)):
            (stage / ".rust-anything" / f"bench-{name}.json").write_text(json.dumps({"Scenario": {"cases": 2, "ns": ns}}))
        rows = [{"fn": "Scenario", "cases": 2, "original_ns": 200, "rust_ns": 400, "speedup": 0.5}]
        return stage, evidence, [case], [{"ok": canonical}, {"error": "verifier input is required"}], json.dumps(rows)

    def test_benchmark_requires_complete_successful_fixture_passes(self):
        with tempfile.TemporaryDirectory() as temporary:
            arguments = self.benchmark_fixture(Path(temporary))
            audit = SDK.benchmark_audit(*arguments)
            self.assertEqual(audit["successful_fixture_passes"], {"go": 2, "rust": 2})
            self.assertEqual(audit["timing"]["speedup"], 0.5)
            incomplete = arguments[1] / "rust-1/canonical.json"
            incomplete.unlink()
            with self.assertRaises(FileNotFoundError):
                SDK.benchmark_audit(*arguments)
            incomplete_directory = arguments[1] / "rust-1"
            for path in incomplete_directory.iterdir():
                path.unlink()
            incomplete_directory.rmdir()
            with self.assertRaisesRegex(ValueError, "complete successful"):
                SDK.benchmark_audit(*arguments)

    def test_benchmark_rejects_swallowed_error_and_misleading_timing(self):
        with tempfile.TemporaryDirectory() as temporary:
            arguments = self.benchmark_fixture(Path(temporary))
            path = arguments[1] / "go-0/observation.json"
            original = path.read_bytes()
            path.write_text(json.dumps({"id": "actual-transport", "reply": {"error": "native child failed"}}))
            with self.assertRaisesRegex(ValueError, "failed or differs"):
                SDK.benchmark_audit(*arguments)
            path.write_bytes(original)
            rows = json.loads(arguments[-1])
            rows[0]["rust_ns"] = 1
            with self.assertRaisesRegex(ValueError, "actual driver"):
                SDK.benchmark_audit(*arguments[:-1], json.dumps(rows))
            (arguments[0] / ".rust-anything/bench-rust.json").write_text('{"Scenario":{"cases":1,"ns":400}}')
            with self.assertRaisesRegex(ValueError, "actual Scenario cases"):
                SDK.benchmark_audit(*arguments)

    def test_benchmark_accounts_for_exact_generated_string_buffer_retry(self):
        with tempfile.TemporaryDirectory() as temporary:
            arguments = self.benchmark_fixture(Path(temporary))
            stage, evidence, corpus, recorded, output = arguments
            case = corpus[0]
            observation = {"id": case["id"], "reply": {"error": "", "value": "x" * 300}}
            canonical = FIXTURE.canonical_observation(case, observation)
            recorded[0]["ok"] = canonical
            for directory in evidence.iterdir():
                (directory / "observation.json").write_text(json.dumps(observation))
                (directory / "canonical.json").write_text(canonical + "\n")
            for attempt in range(2, 4):
                directory = evidence / f"rust-{attempt}"
                directory.mkdir()
                (directory / "case.json").write_text(json.dumps(case))
                (directory / "observation.json").write_text(json.dumps(observation))
                (directory / "canonical.json").write_text(canonical + "\n")
            audit = SDK.benchmark_audit(stage, evidence, corpus, recorded, output)
            self.assertEqual(audit["successful_fixture_passes"], {"go": 2, "rust": 2})
            self.assertEqual(audit["actual_fixture_calls"], {"go": 2, "rust": 4})
            for path in (evidence / "rust-3").iterdir():
                path.unlink()
            (evidence / "rust-3").rmdir()
            with self.assertRaisesRegex(ValueError, "output-buffer retry"):
                SDK.benchmark_audit(stage, evidence, corpus, recorded, output)

    def test_benchmark_rejects_unreviewed_output_buffer_contract(self):
        with tempfile.TemporaryDirectory() as temporary:
            arguments = self.benchmark_fixture(Path(temporary))
            wrapper = arguments[0] / "go/verifiersdk.go"
            wrapper.write_text(wrapper.read_text().replace("[256]", "[512]"))
            with self.assertRaisesRegex(ValueError, "reviewed single buffer retry"):
                SDK.benchmark_audit(*arguments)

    def test_failed_or_cancelled_staging_retains_owned_binaries_until_shutdown_verified(self):
        for failure in (ValueError("fixture failed"), SDK.VERIFIER.Cancelled("shutdown unverified"), None):
            with self.subTest(failure=type(failure).__name__), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                for name in ("rust", ".tmp", "evidence"):
                    (root / name).mkdir()
                qualification = object.__new__(SDK.Qualification)
                qualification.run = SimpleNamespace(state=root / "evidence")
                qualification.failures = []
                def execute():
                    with qualification.staging() as (stage, scratch):
                        (stage / "driver").write_bytes(b"unexecuted owned process fixture")
                        (scratch / "consumer").write_bytes(b"unexecuted owned process fixture")
                        if failure is not None:
                            raise failure
                        qualification.failures.append({"name": "failed checked phase"})
                with patch.object(SDK, "ROOT", root):
                    if failure is None:
                        execute()
                    else:
                        with self.assertRaises(type(failure)):
                            execute()
                receipt = json.loads((root / "evidence/staging-cleanup.json").read_text())
                self.assertTrue(all(item["retained"] for item in receipt["paths"]))
                for item in receipt["paths"]:
                    self.assertTrue(Path(item["path"]).is_dir())

    def test_successful_staging_retains_text_then_removes_only_its_directories(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name in ("rust", ".tmp", "evidence"):
                (root / name).mkdir()
            unowned = root / ".tmp/unowned"
            unowned.mkdir()
            qualification = object.__new__(SDK.Qualification)
            qualification.run = SimpleNamespace(state=root / "evidence")
            qualification.failures = []
            with patch.object(SDK, "ROOT", root), qualification.staging() as (stage, _scratch):
                (stage / "receipt.json").write_text('{"actual":"retained before cleanup"}')
            receipt = json.loads((root / "evidence/staging-cleanup.json").read_text())
            self.assertTrue(receipt["all_checks_completed"])
            self.assertTrue(receipt["text_evidence_retained"])
            self.assertFalse(any(item["retained"] for item in receipt["paths"]))
            self.assertTrue(unowned.is_dir())
            self.assertEqual(json.loads((root / "evidence/generated/receipt.json").read_text()),
                             {"actual": "retained before cleanup"})

    def test_failed_stage_retains_exact_generated_sources(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            qualification = object.__new__(SDK.Qualification)
            qualification.run = SimpleNamespace(state=root / "evidence")
            stage = root / "stage"
            (stage / "src").mkdir(parents=True)
            (stage / "src/port.rs").write_bytes(b"partial source remains evidence\n")
            for name in ("go/shadow.go", ".rust-anything/go-original/main.go",
                         ".rust-anything/bench-original.json", "managed-reference-bench.json"):
                source = stage / name
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_bytes(b"partial generated text remains evidence\n")
            binary = stage / ".rust-anything/go-original/driver"
            binary.write_bytes(b"unexecuted binary fixture")
            qualification.retain_generated(stage)
            self.assertEqual((root / "evidence/generated/src/port.rs").read_bytes(),
                             (stage / "src/port.rs").read_bytes())
            for name in ("go/shadow.go", ".rust-anything/go-original/main.go",
                         ".rust-anything/bench-original.json", "managed-reference-bench.json"):
                self.assertEqual((root / "evidence/generated" / name).read_bytes(), (stage / name).read_bytes())
            self.assertFalse((root / "evidence/generated/.rust-anything/go-original/driver").exists())


if __name__ == "__main__":
    unittest.main()
