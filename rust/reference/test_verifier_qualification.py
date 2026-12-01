"""Hermetic orchestration contracts; Python transports establish no Rust parity."""
from __future__ import annotations

import importlib.util
import contextlib
import copy
import ctypes
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


controller = load("standalone_verifier_controller", ROOT / "rust/reference/verifier-qualification.py")
reference = load("standalone_verifier_reference", ROOT / "rust/verify-release-rs/reference/qualify.py")


def transport(source):
    return [sys.executable, "-B", "-u", "-c", source]


def records(path, values):
    path.write_text("".join(json.dumps(value) + "\n" for value in values), encoding="utf-8")


class ReplayContracts(unittest.TestCase):
    """Synthetic replies test evidence rejection, never application behavior."""
    def test_network_retry_selects_only_failed_native_target_and_is_not_full_acceptance(self):
        self.assert_target_phase("network", "network_contracts")

    def test_contract_retry_selects_only_failed_native_target_and_is_not_full_acceptance(self):
        self.assert_target_phase("contracts", "contracts")

    def test_boundary_retry_runs_tests_without_claiming_full_acceptance(self):
        self.assert_target_phase("boundaries", None)

    def assert_target_phase(self, phase, target):
        with tempfile.TemporaryDirectory(prefix="verifier-network-phase-test-") as temporary:
            directory = Path(temporary)
            run = mock.Mock(state=directory, failures=[], results=[], env={}, platform_target="linux/amd64")
            run.identity.side_effect = lambda: controller.write_json(
                directory / "identity.json", {"rust": f"release: {controller.TOOLCHAIN}\n"})
            expected_go = next(line.split()[1] for line in (ROOT / "go.mod").read_text().split("\n")
                               if line.startswith("toolchain "))
            run.command.return_value = f"go version {expected_go} linux/amd64\n".encode()
            run.attempt.side_effect = lambda name, operation: operation()
            with mock.patch.object(controller, "Run", return_value=run), mock.patch.object(
                    controller, "source_identity", return_value={"synthetic": "phase selection only"}), mock.patch.object(
                    controller.HISTORY, "capture", return_value={"synthetic": "capture plumbing only"}), mock.patch.object(
                    controller, "resolve_lock", return_value="1" * 64), mock.patch.object(
                    controller, "retain_decoder_backend"), mock.patch.object(
                    controller, "require_lock"), mock.patch.object(controller, "require_sources"):
                self.assertEqual(controller.qualify(directory, phase=phase), [])
            cargo_checks = [call for call in run.check.call_args_list if call.args[1][0] == "cargo"]
            if phase == "boundaries":
                self.assertEqual([call.args[0] for call in cargo_checks], ["fetch-locked-rust", "format",
                    "strict-clippy", "boundary-unit-tests", "boundary-io-tests", "boundary-timezone-tests"])
            else:
                self.assertEqual([call.args[0] for call in cargo_checks], ["fetch-locked-rust", f"focused-{phase}-tests"])
                self.assertEqual(cargo_checks[-1], mock.call(
                    f"focused-{phase}-tests", ["cargo", "test", "--manifest-path", str(controller.MANIFEST),
                                              "--locked", "--offline", "--all-features", "--test", target], 900))
            result = json.loads((directory / "result.json").read_text())
            self.assertEqual(result["phase"], phase)
            self.assertFalse(result["full_replay"])
            self.assertFalse(any("replay" in call.args[0] for call in run.check.call_args_list))

    def test_focused_checks_select_decoder_and_real_network_tests_without_full_replay(self):
        run = mock.Mock()
        controller.focused_checks(run, lambda *args: ["cargo", *args])
        self.assertEqual(run.check.call_args_list, [
            mock.call("focused-decoder-tests", ["cargo", "test", "--locked", "--offline",
                                               "--all-features", "--lib"], 900),
            mock.call("focused-network-tests", ["cargo", "test", "--locked", "--offline",
                                               "--all-features", "--test", "network_contracts"], 900),
        ])

    def test_boundary_checks_run_private_io_and_actual_timezone_tests(self):
        run = mock.Mock()
        controller.boundary_checks(run, lambda *args: ["cargo", *args])
        self.assertEqual(run.check.call_args_list, [
            mock.call("boundary-unit-tests", ["cargo", "test", "--locked", "--offline",
                                             "--all-features", "--lib"], 900),
            mock.call("boundary-io-tests", ["cargo", "test", "--locked", "--offline",
                                           "--all-features", "--test", "io_boundaries"], 900),
            mock.call("boundary-timezone-tests", ["cargo", "test", "--manifest-path",
                str(ROOT / "rust/go-timezone-rs/Cargo.toml"), "--locked", "--offline", "--lib"], 900),
        ])

    def test_all_corpora_require_the_same_valid_captured_timezone_identity(self):
        identity = {"synthetic": "capture equality guard only"}
        receipt = {"timezone_build": identity, "binary_sha256": "2" * 64}
        children = ("review-boundaries", "yaml-boundaries", "network-boundaries", "gzip-boundaries", "gzip-window-boundaries", "yaml-review-boundaries", "yaml-numeric-boundaries")
        with tempfile.TemporaryDirectory(prefix="verifier-capture-proof-test-") as temporary:
            directory = Path(temporary)
            controller.write_json(directory / "provenance.json", receipt)
            for name in children:
                (directory / name).mkdir()
                controller.write_json(directory / name / "provenance.json", {"go": receipt})
            with mock.patch.object(controller.HISTORY, "validate_identity") as validate:
                controller.require_timezone_replay(directory, identity)
                self.assertEqual(validate.call_count, 9)
                for name in children:
                    path = directory / name / "provenance.json"
                    for field, value in (("timezone_build", {}), ("binary_sha256", "3" * 64)):
                        controller.write_json(path, {"go": dict(receipt, **{field: value})})
                        with self.subTest(name=name, field=field), self.assertRaisesRegex(RuntimeError, "differs"):
                            controller.require_timezone_replay(directory, identity)
                    controller.write_json(path, {"go": receipt})
            with mock.patch.object(controller.HISTORY, "validate_identity", side_effect=ValueError("invalid capture")):
                with self.assertRaisesRegex(ValueError, "invalid capture"):
                    controller.require_timezone_replay(directory, identity)

    def test_host_resolution_retains_old_and_new_lockfiles_before_freezing(self):
        with tempfile.TemporaryDirectory(prefix="verifier-lock-test-") as temporary:
            root = Path(temporary)
            crate, evidence = root / "crate", root / "evidence"
            crate.mkdir()
            evidence.mkdir()
            lock = crate / "Cargo.lock"
            lock.write_bytes(b"old graph\n")
            def command(name, argv, timeout, env):
                self.assertEqual(name, "resolve-lockfile")
                self.assertEqual(argv, ["cargo", "generate-lockfile"])
                self.assertEqual((evidence / "Cargo.previous.lock").read_bytes(), b"old graph\n")
                lock.write_bytes(b"resolved graph\n")
            run = SimpleNamespace(state=evidence, command=command)
            with mock.patch.object(controller, "CRATE", crate):
                actual = controller.resolve_lock(run, lambda verb: ["cargo", verb], {})
                controller.require_lock(actual)
                lock.write_bytes(b"mutated graph\n")
                with self.assertRaisesRegex(RuntimeError, "changed after retention"):
                    controller.require_lock(actual)
            self.assertEqual((evidence / "Cargo.lock").read_bytes(), b"resolved graph\n")
            proof = json.loads((evidence / "lockfile.json").read_text())
            self.assertTrue(proof["resolution_complete"])
            self.assertEqual(proof["sha256"], proof["retained_sha256"])
            self.assertNotEqual(proof["sha256"], proof["previous_sha256"])

    def test_failed_resolution_preserves_both_states_and_cannot_continue(self):
        with tempfile.TemporaryDirectory(prefix="verifier-lock-failure-test-") as temporary:
            root = Path(temporary)
            crate, evidence = root / "crate", root / "evidence"
            crate.mkdir()
            evidence.mkdir()
            lock = crate / "Cargo.lock"
            lock.write_bytes(b"prior\n")
            def command(*_):
                lock.write_bytes(b"partial\n")
                raise RuntimeError("registry unavailable")
            run = SimpleNamespace(state=evidence, command=command)
            with mock.patch.object(controller, "CRATE", crate):
                with self.assertRaisesRegex(RuntimeError, "registry unavailable"):
                    controller.resolve_lock(run, lambda verb: ["cargo", verb], {})
            self.assertEqual((evidence / "Cargo.previous.lock").read_bytes(), b"prior\n")
            self.assertEqual((evidence / "Cargo.lock").read_bytes(), b"partial\n")
            self.assertFalse(json.loads((evidence / "lockfile.json").read_text())["resolution_complete"])

    def test_controller_accepts_only_exact_missing_inventory_permutation(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            output, sources = self.replay(directory)
            inputs = controller.read_records(directory / "inputs.jsonl")
            case = reference.unordered_fixture()
            index = next(i for i, value in enumerate(inputs) if value == case)
            lines = ["missing asset checksums.txt"] + [
                f"missing asset demo{version}_{os_name}_{arch}.tar.gz"
                for version in ("", "_" + reference.VERSION)
                for os_name in ("linux", "darwin") for arch in ("amd64", "arm64")]
            output[index] = {"id": case["id"], "reply": {"error": "\n".join(lines), "stdout": "", "value": None}, "requests": []}
            records(directory / "original-1.jsonl", output)
            original = (directory / "original-1.jsonl").read_bytes()
            output[index]["reply"]["error"] = "\n".join(reversed(lines))
            records(directory / "original-2.jsonl", output)
            records(directory / "candidate.jsonl", output)
            controller.require_replay(directory, sources)
            self.assertEqual((directory / "original-1.jsonl").read_bytes(), original)
            output[index]["reply"]["error"] += "\n" + lines[0]
            records(directory / "candidate.jsonl", output)
            controller.write_json(directory / "diff.json", {"cases": len(output), "differences": [case["id"]], "unstable_originals": []})
            with self.assertRaisesRegex(RuntimeError, "0 unstable originals, 1 native differences"):
                controller.require_replay(directory, sources)

    def replay(self, directory):
        inputs = reference.cases()
        output = [{"id": row["id"], "reply": {"error": "second\nfirst", "value": None}, "requests": []}
                  for row in inputs]
        for row in output:
            if row["id"] == "assets-multiple-missing":
                row["reply"]["error"] = "\n".join(["missing asset checksums.txt"] + [
                    f"missing asset demo{version}_{os_name}_{arch}.tar.gz"
                    for version in ("", "_" + reference.VERSION)
                    for os_name in ("linux", "darwin") for arch in ("amd64", "arm64")])
        records(directory / "inputs.jsonl", inputs)
        for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl"):
            records(directory / name, output)
        controller.write_json(directory / "stability.json", {"cases": len(inputs), "unstable": [], "ordering_waivers": []})
        controller.write_json(directory / "diff.json", {"cases": len(inputs), "differences": [], "unstable_originals": []})
        sources = {name: "1" * 64 for name in ("scripts/verify-release/main.go", "scripts/verify-release/native.go",
                                              "rust/verify-release-rs/reference/adapter.go.txt")}
        controller.write_json(directory / "provenance.json", {"sources": sources, "binary_sha256": "2" * 64})
        return output, sources

    def test_exact_current_corpus_and_sources(self):
        corpus = reference.cases()
        self.assertEqual(len(corpus), controller.CASE_COUNT)
        self.assertEqual(len({case["id"] for case in corpus}), controller.CASE_COUNT)
        identities = controller.source_identity()
        self.assertIn("rust/verify-release-rs/reference/qualify.py", identities)
        self.assertNotIn("rust/verify-release-rs/Cargo.lock", identities)
        self.assertTrue(all("\\" not in name for name in identities))

    def test_complete_paired_evidence_is_required(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            output, sources = self.replay(directory)
            controller.require_replay(directory, sources)
            for candidate in (output[:-1], [output[0], *output[:-1]], list(reversed(output))):
                with self.subTest(candidate=candidate[0]["id"]):
                    records(directory / "candidate.jsonl", candidate)
                    with self.assertRaisesRegex(RuntimeError, "missing, repeated or reordered"):
                        controller.require_replay(directory, sources)

    def test_unstable_original_and_full_multi_errors_still_fail(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            output, sources = self.replay(directory)
            output[0]["reply"]["error"] = "first\nsecond"
            records(directory / "original-2.jsonl", output)
            controller.write_json(directory / "stability.json", {"cases": len(output), "unstable": [output[0]["id"]], "ordering_waivers": []})
            controller.write_json(directory / "diff.json", {"cases": len(output), "differences": [], "unstable_originals": [output[0]["id"]]})
            with self.assertRaisesRegex(RuntimeError, "1 unstable originals, 0 native differences"):
                controller.require_replay(directory, sources)
            self.assertEqual(controller.read_records(directory / "original-2.jsonl")[0]["reply"]["error"], "first\nsecond")

    def test_candidate_difference_cannot_be_summary_waived(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            output, sources = self.replay(directory)
            output[0]["reply"]["error"] = "normalized"
            records(directory / "candidate.jsonl", output)
            with self.assertRaisesRegex(RuntimeError, "summary does not match"):
                controller.require_replay(directory, sources)
            controller.write_json(directory / "diff.json", {"cases": len(output), "differences": [output[0]["id"]], "unstable_originals": []})
            with self.assertRaisesRegex(RuntimeError, "0 unstable originals, 1 native differences"):
                controller.require_replay(directory, sources)

    def test_stale_reference_and_incomplete_input_are_rejected(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            _, sources = self.replay(directory)
            with self.assertRaisesRegex(RuntimeError, "provenance"):
                controller.require_replay(directory, dict(sources, **{"scripts/verify-release/main.go": "3" * 64}))
            records(directory / "inputs.jsonl", controller.read_records(directory / "inputs.jsonl")[:-1])
            with self.assertRaisesRegex(RuntimeError, "input count"):
                controller.require_replay(directory, sources)

    def test_same_ids_do_not_let_changed_original_inputs_pass(self):
        with tempfile.TemporaryDirectory(prefix="verifier-input-identity-") as temporary:
            directory = Path(temporary)
            _, sources = self.replay(directory)
            inputs = controller.read_records(directory / "inputs.jsonl")
            inputs[0]["input"]["unrecognized_test_mutation"] = True
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ from the current original corpus"):
                controller.require_replay(directory, sources)


class YamlBoundaryContracts(unittest.TestCase):
    """Synthetic replies exercise guards, never stand in for original behavior."""

    review = False
    numeric = False

    def inputs(self):
        module = controller.yaml_module()
        return module.numeric_cases() if self.numeric else module.review_cases() if self.review else module.cases()

    def input_path(self):
        module = controller.yaml_module()
        return module.NUMERIC_INPUTS if self.numeric else module.REVIEW_INPUTS if self.review else module.INPUTS

    def require(self, directory, sources):
        controller.require_yaml(directory, sources, review=self.review, numeric=self.numeric,
                                candidate_sha256="3" * 64 if self.review or self.numeric else None)

    def replay(self, directory):
        inputs = self.inputs()
        module = controller.yaml_module()
        path = self.input_path()
        if self.review or self.numeric:
            (directory / "inputs.jsonl").write_bytes(path.read_bytes())
        else:
            records(directory / "inputs.jsonl", inputs)
        output = [{"id": row["id"], "reply": {"error": "one\ntwo", "value": None}, "requests": []}
                  for row in inputs]
        for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl"):
            records(directory / name, output)
        controller.write_json(directory / "diff.json", {
            "cases": len(inputs), "differences": [], "unstable_originals": [], "ordering_waivers": []})
        sources = controller.source_identity()
        go = {name: sources[name] for name in (
            "scripts/verify-release/main.go", "scripts/verify-release/native.go",
            "rust/verify-release-rs/reference/adapter.go.txt")}
        provenance = {
            "go": {"sources": go, "binary_sha256": "2" * 64},
            "generator_sha256": sources["rust/verify-release-rs/reference/yaml_boundaries.py"],
            "inputs_sha256": sources[path.relative_to(ROOT).as_posix()],
        }
        if self.review or self.numeric:
            provenance.update(candidate_sha256="3" * 64,
                              qualify_sha256=sources["rust/verify-release-rs/reference/qualify.py"])
        controller.write_json(directory / "provenance.json", provenance)
        return inputs, output, sources

    def test_partial_repeated_and_reordered_observations_are_rejected(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-test-") as temporary:
            directory = Path(temporary)
            _, output, sources = self.replay(directory)
            self.require(directory, sources)
            for rows in (output[:-1], [output[0], *output[:-1]], list(reversed(output))):
                records(directory / "candidate.jsonl", rows)
                with self.assertRaisesRegex(RuntimeError, "incomplete or reordered"):
                    self.require(directory, sources)

    def test_full_diagnostics_have_no_ordering_or_summary_exception(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            output[0]["reply"]["error"] = "two\none"
            records(directory / "candidate.jsonl", output)
            with self.assertRaisesRegex(RuntimeError, "summary differs"):
                self.require(directory, sources)
            controller.write_json(directory / "diff.json", {
                "cases": len(inputs), "differences": [inputs[0]["id"]], "unstable_originals": [], "ordering_waivers": []})
            with self.assertRaisesRegex(RuntimeError, "0 unstable originals, 1 native differences"):
                self.require(directory, sources)

    def test_input_bytes_and_reference_provenance_are_required(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-test-") as temporary:
            directory = Path(temporary)
            inputs, _, sources = self.replay(directory)
            inputs[0]["input"]["data"] = "AA=="
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ"):
                self.require(directory, sources)
            if self.review or self.numeric:
                (directory / "inputs.jsonl").write_bytes(self.input_path().read_bytes())
            else:
                records(directory / "inputs.jsonl", self.inputs())
            provenance = json.loads((directory / "provenance.json").read_text())
            for key in ("go", "generator_sha256", "inputs_sha256"):
                changed = dict(provenance)
                changed.pop(key)
                controller.write_json(directory / "provenance.json", changed)
                with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                    self.require(directory, sources)

    def test_unstable_originals_cannot_be_waived(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-stability-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            output[0]["reply"]["error"] = "two\none"
            records(directory / "original-2.jsonl", output)
            summary = {"cases": len(inputs), "differences": [],
                       "unstable_originals": [inputs[0]["id"]], "ordering_waivers": []}
            controller.write_json(directory / "diff.json", dict(summary, ordering_waivers=[inputs[0]["id"]]))
            with self.assertRaisesRegex(RuntimeError, "summary differs"):
                self.require(directory, sources)
            controller.write_json(directory / "diff.json", summary)
            with self.assertRaisesRegex(RuntimeError, "1 unstable originals, 0 native differences"):
                self.require(directory, sources)


class YamlReviewBoundaryContracts(YamlBoundaryContracts):
    """The additive review inputs retain every original YAML rejection guard."""

    review = True

    def test_actual_candidate_recorder_and_exact_raw_input_binding_are_required(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-review-binding-test-") as temporary:
            directory = Path(temporary)
            inputs, _, sources = self.replay(directory)
            self.require(directory, sources)
            for candidate in (None, "4" * 64):
                with self.subTest(candidate=candidate), self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                    controller.require_yaml(directory, sources, review=self.review, numeric=self.numeric,
                                            candidate_sha256=candidate)
            original = json.loads((directory / "provenance.json").read_text())
            for key in ("candidate_sha256", "qualify_sha256"):
                for value in (None, "0" * 64):
                    changed = dict(original)
                    if value is None:
                        changed.pop(key)
                    else:
                        changed[key] = value
                    controller.write_json(directory / "provenance.json", changed)
                    with self.subTest(key=key, value=value), self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                        self.require(directory, sources)
            controller.write_json(directory / "provenance.json", original)
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                self.require(directory, sources)

    def test_count_and_cross_cohort_overlap_are_rejected(self):
        with tempfile.TemporaryDirectory(prefix="verifier-yaml-review-ids-test-") as temporary:
            directory = Path(temporary)
            inputs, _, sources = self.replay(directory)
            module = controller.yaml_module()
            with mock.patch.object(controller, "yaml_module", return_value=module):
                with mock.patch.object(module, "numeric_cases" if self.numeric else "review_cases", return_value=inputs[:-1]):
                    records(directory / "inputs.jsonl", inputs[:-1])
                    with self.assertRaisesRegex(RuntimeError, "missing, repeated or overlapping IDs"):
                        self.require(directory, sources)
                (directory / "inputs.jsonl").write_bytes(self.input_path().read_bytes())
                with mock.patch.object(module, "cases", return_value=[inputs[0]]):
                    with self.assertRaisesRegex(RuntimeError, "missing, repeated or overlapping IDs"):
                        self.require(directory, sources)


class YamlNumericBoundaryContracts(YamlReviewBoundaryContracts):
    """Numeric probes require genuine, complete, exactly bound observations."""

    review = False
    numeric = True


class NetworkBoundaryContracts(unittest.TestCase):
    """Synthetic observations test evidence rejection, never network parity."""

    def replay(self, directory):
        inputs = reference.review_module().network_cases(vars(reference))
        records(directory / "inputs.jsonl", inputs)
        output = [{"id": row["id"], "reply": {"error": "first\nsecond", "stdout": ""},
                   "requests": []} for row in inputs]
        for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl"):
            records(directory / name, output)
        controller.write_json(directory / "diff.json", {
            "cases": len(inputs), "differences": [], "unstable_originals": [], "ordering_waivers": []})
        sources = controller.source_identity()
        go = {name: sources[name] for name in (
            "scripts/verify-release/main.go", "scripts/verify-release/native.go",
            "rust/verify-release-rs/reference/adapter.go.txt")}
        controller.write_json(directory / "provenance.json", {
            "go": {"sources": go, "binary_sha256": "2" * 64},
            "generator_sha256": sources["rust/verify-release-rs/reference/review_boundaries.py"],
            "qualify_sha256": sources["rust/verify-release-rs/reference/qualify.py"],
            "inputs_sha256": controller.digest(directory / "inputs.jsonl"),
        })
        return inputs, output, sources

    def test_all_wire_inputs_and_ordered_replies_are_required(self):
        with tempfile.TemporaryDirectory(prefix="verifier-network-proof-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            controller.require_network(directory, sources)
            for rows in (output[:-1], [output[0], *output[:-1]], list(reversed(output))):
                records(directory / "candidate.jsonl", rows)
                with self.assertRaisesRegex(RuntimeError, "incomplete or reordered"):
                    controller.require_network(directory, sources)
            records(directory / "candidate.jsonl", output)
            inputs[0]["input"]["unexpected"] = "mutated"
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ"):
                controller.require_network(directory, sources)

    def test_network_errors_and_unstable_originals_cannot_be_summary_waived(self):
        with tempfile.TemporaryDirectory(prefix="verifier-network-proof-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            changed = copy.deepcopy(output)
            changed[0]["reply"]["error"] = "second\nfirst"
            records(directory / "candidate.jsonl", changed)
            with self.assertRaisesRegex(RuntimeError, "summary differs"):
                controller.require_network(directory, sources)
            controller.write_json(directory / "diff.json", {
                "cases": len(inputs), "differences": [inputs[0]["id"]],
                "unstable_originals": [], "ordering_waivers": []})
            with self.assertRaisesRegex(RuntimeError, "0 unstable originals, 1 native differences"):
                controller.require_network(directory, sources)
            records(directory / "candidate.jsonl", output)
            records(directory / "original-2.jsonl", changed)
            controller.write_json(directory / "diff.json", {
                "cases": len(inputs), "differences": [],
                "unstable_originals": [inputs[0]["id"]], "ordering_waivers": []})
            with self.assertRaisesRegex(RuntimeError, "1 unstable originals, 0 native differences"):
                controller.require_network(directory, sources)

    def test_reference_generators_and_raw_inputs_must_have_current_hashes(self):
        with tempfile.TemporaryDirectory(prefix="verifier-network-proof-test-") as temporary:
            directory = Path(temporary)
            _, _, sources = self.replay(directory)
            original = json.loads((directory / "provenance.json").read_text())
            for key in ("go", "generator_sha256", "qualify_sha256", "inputs_sha256"):
                changed = copy.deepcopy(original)
                changed[key] = {} if key == "go" else "0" * 64
                controller.write_json(directory / "provenance.json", changed)
                with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                    controller.require_network(directory, sources)


class GzipBoundaryContracts(unittest.TestCase):
    """Synthetic replies prove evidence rejection, never decoder compatibility."""

    def replay(self, directory, *, window=False):
        module = reference.gzip_module()
        inputs = module.window_cases() if window else module.cases()
        (directory / "inputs.jsonl").write_bytes((module.WINDOW_INPUTS if window else module.INPUTS).read_bytes())
        output = [{"id": row["id"], "reply": {"error": "first\nsecond", "value": ""},
                   "requests": []} for row in inputs]
        for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl"):
            records(directory / name, output)
        controller.write_json(directory / "diff.json", {
            "cases": len(inputs), "differences": [], "unstable_originals": [], "ordering_waivers": []})
        sources = controller.source_identity()
        go = {name: sources[name] for name in (
            "scripts/verify-release/main.go", "scripts/verify-release/native.go",
            "rust/verify-release-rs/reference/adapter.go.txt")}
        controller.write_json(directory / "provenance.json", {
            "go": {"sources": go, "binary_sha256": "2" * 64}, "candidate_sha256": "3" * 64,
            "generator_sha256": sources["rust/verify-release-rs/reference/gzip_boundaries.py"],
            "qualify_sha256": sources["rust/verify-release-rs/reference/qualify.py"],
            "inputs_sha256": controller.digest(directory / "inputs.jsonl"),
            "source_sha256": {name: sources[name] for name in module.SOURCES},
        })
        return inputs, output, sources

    def test_window_partial_body_and_exact_input_are_required_separately(self):
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-window-proof-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory, window=True)
            controller.require_gzip(directory, sources, "3" * 64, window=True)
            for records_to_remove in ([], [output[0], output[0]]):
                records(directory / "candidate.jsonl", records_to_remove)
                with self.assertRaisesRegex(RuntimeError, "incomplete or reordered"):
                    controller.require_gzip(directory, sources, "3" * 64, window=True)
            truncated = copy.deepcopy(output)
            truncated[0]["reply"]["value"] = "shorter partial body"
            records(directory / "candidate.jsonl", truncated)
            controller.write_json(directory / "diff.json", {
                "cases": 1, "differences": [inputs[0]["id"]], "unstable_originals": [], "ordering_waivers": []})
            with self.assertRaisesRegex(RuntimeError, "1 native differences"):
                controller.require_gzip(directory, sources, "3" * 64, window=True)
            inputs[0]["routes"]["/"]["raw_response"] = ""
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ"):
                controller.require_gzip(directory, sources, "3" * 64, window=True)

    def test_inputs_and_complete_observations_cannot_be_replaced(self):
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-proof-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            controller.require_gzip(directory, sources, "3" * 64)
            for rows in (output[:-1], [output[0], *output[:-1]], list(reversed(output))):
                records(directory / "candidate.jsonl", rows)
                with self.assertRaisesRegex(RuntimeError, "incomplete or reordered"):
                    controller.require_gzip(directory, sources, "3" * 64)
            records(directory / "candidate.jsonl", output)
            inputs[0]["input"]["timeout_ms"] += 1
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ"):
                controller.require_gzip(directory, sources, "3" * 64)

    def test_errors_and_original_instability_are_never_waived(self):
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-proof-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            changed = copy.deepcopy(output)
            changed[0]["reply"]["error"] = "second\nfirst"
            for target in ("candidate.jsonl", "original-2.jsonl"):
                records(directory / target, changed)
                with self.assertRaisesRegex(RuntimeError, "summary differs"):
                    controller.require_gzip(directory, sources, "3" * 64)
                controller.write_json(directory / "diff.json", {
                    "cases": len(inputs), "ordering_waivers": [],
                    "differences": [inputs[0]["id"]] if target == "candidate.jsonl" else [],
                    "unstable_originals": [inputs[0]["id"]] if target == "original-2.jsonl" else []})
                with self.assertRaisesRegex(RuntimeError, "boundaries:"):
                    controller.require_gzip(directory, sources, "3" * 64)
                records(directory / target, output)
                controller.write_json(directory / "diff.json", {
                    "cases": len(inputs), "ordering_waivers": [], "differences": [], "unstable_originals": []})

    def test_provenance_binds_both_executables_and_all_integrated_sources(self):
        with tempfile.TemporaryDirectory(prefix="verifier-gzip-proof-test-") as temporary:
            directory = Path(temporary)
            _, _, sources = self.replay(directory)
            original = json.loads((directory / "provenance.json").read_text())
            for key in original:
                changed = copy.deepcopy(original)
                changed.pop(key)
                controller.write_json(directory / "provenance.json", changed)
                with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                    controller.require_gzip(directory, sources, "3" * 64)
            controller.write_json(directory / "provenance.json", original)
            with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                controller.require_gzip(directory, sources, "4" * 64)


class ReviewBoundaryContracts(unittest.TestCase):
    """Synthetic replies test rejection guards; they are never oracle evidence."""

    def replay(self, directory):
        inputs = reference.review_module().cases(vars(reference))
        records(directory / "inputs.jsonl", inputs)
        output = [{"id": row["id"], "reply": {"error": "first\nsecond", "stdout": "", "value": None}, "requests": []}
                  for row in inputs]
        for name in ("original-1.jsonl", "original-2.jsonl", "candidate.jsonl"):
            records(directory / name, output)
        controller.write_json(directory / "diff.json", {"cases": len(inputs), "differences": [], "unstable_originals": [], "ordering_waivers": []})
        sources = controller.source_identity()
        go = {name: sources[name] for name in ("scripts/verify-release/main.go", "scripts/verify-release/native.go",
                                               "rust/verify-release-rs/reference/adapter.go.txt")}
        controller.write_json(directory / "provenance.json", {
            "go": {"sources": go, "binary_sha256": "2" * 64},
            "generator_sha256": sources["rust/verify-release-rs/reference/review_boundaries.py"],
            "inputs_sha256": sources["rust/verify-release-rs/tests/review_boundaries.inputs.jsonl"],
        })
        return inputs, output, sources

    def test_separate_corpus_requires_full_ordered_observations(self):
        with tempfile.TemporaryDirectory(prefix="verifier-review-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            self.assertEqual(len(inputs), 82)
            self.assertFalse({row["id"] for row in inputs} & {row["id"] for row in reference.cases()})
            controller.require_review(directory, sources)
            for broken in (output[:-1], [output[0], *output[:-1]], list(reversed(output))):
                records(directory / "candidate.jsonl", broken)
                with self.assertRaisesRegex(RuntimeError, "incomplete or reordered"):
                    controller.require_review(directory, sources)

    def test_boundary_errors_have_no_unordered_or_summary_exception(self):
        with tempfile.TemporaryDirectory(prefix="verifier-review-test-") as temporary:
            directory = Path(temporary)
            inputs, output, sources = self.replay(directory)
            output[0]["reply"]["error"] = "second\nfirst"
            records(directory / "candidate.jsonl", output)
            with self.assertRaisesRegex(RuntimeError, "summary differs"):
                controller.require_review(directory, sources)
            controller.write_json(directory / "diff.json", {"cases": len(inputs), "differences": [inputs[0]["id"]],
                                  "unstable_originals": [], "ordering_waivers": []})
            with self.assertRaisesRegex(RuntimeError, "0 unstable originals, 1 native differences"):
                controller.require_review(directory, sources)

    def test_boundary_input_bytes_and_provenance_are_bound(self):
        with tempfile.TemporaryDirectory(prefix="verifier-review-test-") as temporary:
            directory = Path(temporary)
            inputs, _, sources = self.replay(directory)
            inputs[0]["input"]["unexpected"] = "mutated"
            records(directory / "inputs.jsonl", inputs)
            with self.assertRaisesRegex(RuntimeError, "inputs differ"):
                controller.require_review(directory, sources)
            records(directory / "inputs.jsonl", reference.review_module().cases(vars(reference)))
            original = json.loads((directory / "provenance.json").read_text())
            for key in ("generator_sha256", "inputs_sha256", "go"):
                provenance = copy.deepcopy(original)
                provenance[key] = {} if key == "go" else "0" * 64
                controller.write_json(directory / "provenance.json", provenance)
                with self.assertRaisesRegex(RuntimeError, "provenance is stale"):
                    controller.require_review(directory, sources)


class DecoderBackendContracts(unittest.TestCase):
    def metadata(self):
        return {"packages": [
            {"id": "verifier", "name": "cron-person-verify-release", "version": "0.1.0",
             "manifest_path": str(controller.MANIFEST)},
            {"id": "flate", "name": "flate2", "version": "1.1.11"},
            {"id": "miniz", "name": "miniz_oxide", "version": "0.9.1"},
        ], "resolve": {"root": "verifier", "nodes": [
            {"id": "verifier", "features": [], "deps": [{"name": "flate2", "pkg": "flate"}]},
            {"id": "flate", "features": ["rust_backend", "miniz_oxide", "any_impl"],
             "deps": [{"name": "miniz_oxide", "pkg": "miniz"}]},
            {"id": "miniz", "features": [], "deps": []},
        ]}}

    def test_resolved_backend_and_metadata_hash_are_retained(self):
        with tempfile.TemporaryDirectory(prefix="verifier-decoder-test-") as temporary:
            output = json.dumps(self.metadata()).encode()
            run = SimpleNamespace(state=Path(temporary), command=mock.Mock(return_value=output))
            proof = controller.retain_decoder_backend(run, lambda verb, *args: ["cargo", verb, *args])
            self.assertEqual(proof["backend"], "miniz")
            self.assertEqual(proof["features"], ["any_impl", "miniz_oxide", "rust_backend"])
            self.assertEqual(len(proof["metadata_sha256"]), 64)
            self.assertEqual(json.loads((run.state / "decoder-backend.json").read_text()), proof)
            run.command.assert_called_once_with("resolved-decoder-metadata", [
                "cargo", "metadata", "--locked", "--offline", "--all-features", "--format-version=1"])

    def test_unified_alternative_backend_missing_edges_and_versions_are_refused(self):
        for mutation in ("ffi", "zlib-rs", "missing-miniz", "flate-version", "miniz-version", "foreign-root", "missing-root-edge"):
            with self.subTest(mutation=mutation):
                metadata = self.metadata()
                nodes = metadata["resolve"]["nodes"]
                if mutation == "ffi":
                    nodes[1]["features"] += ["any_zlib", "any_c_zlib", "zlib"]
                elif mutation == "zlib-rs":
                    nodes[1]["features"] += ["any_zlib", "zlib-rs"]
                elif mutation == "missing-miniz":
                    nodes[1]["deps"] = []
                elif mutation == "flate-version":
                    metadata["packages"][1]["version"] = "1.1.12"
                elif mutation == "miniz-version":
                    metadata["packages"][2]["version"] = "0.9.2"
                elif mutation == "foreign-root":
                    metadata["packages"][0]["manifest_path"] = str(controller.ROOT / "other/Cargo.toml")
                else:
                    nodes[0]["deps"] = []
                with self.assertRaises(RuntimeError):
                    controller.decoder_backend(json.dumps(metadata).encode())


class CargoAttributionContracts(unittest.TestCase):
    def events(self, output, suffix=""):
        result = []
        for name in sorted(controller.BINARIES):
            path = output / (name + suffix)
            path.write_bytes(name.encode())
            result.append({"reason": "compiler-artifact", "manifest_path": str(controller.MANIFEST),
                           "target": {"name": name, "kind": ["bin"]}, "executable": str(path)})
        return result

    def test_actual_cargo_target_paths_are_retained_and_hashed(self):
        for suffix in ("", ".exe"):
            with self.subTest(suffix=suffix), tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
                output = Path(temporary) / "debug"
                output.mkdir()
                output = output / ".." / "debug"
                run = SimpleNamespace(output=output, state=Path(temporary), executable_suffix=suffix)
                events = self.events(output, suffix)
                found = controller.compiled_binaries("\n".join(json.dumps(event) for event in events).encode(), run)
                self.assertEqual(set(found), controller.BINARIES)
                receipt = json.loads((run.state / "binaries.json").read_text())
                for name in controller.BINARIES:
                    self.assertEqual(receipt[name]["sha256"], receipt[name]["retained_sha256"])
                    self.assertEqual((run.state / "binaries" / (name + suffix)).read_bytes(), name.encode())

    def test_windows_artifact_requires_exe_suffix(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            run = SimpleNamespace(output=directory, state=directory, executable_suffix=".exe")
            events = self.events(directory)
            with self.assertRaisesRegex(RuntimeError, "untrusted Cargo executable attribution"):
                controller.compiled_binaries("\n".join(json.dumps(event) for event in events).encode(), run)

    def test_foreign_duplicate_and_missing_artifacts_fail(self):
        for mutation in ("manifest", "kind", "path", "duplicate", "missing"):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
                directory = Path(temporary)
                run = SimpleNamespace(output=directory, state=directory, executable_suffix="")
                events = self.events(directory)
                if mutation == "manifest":
                    events[0]["manifest_path"] = str(directory / "other-Cargo.toml")
                elif mutation == "kind":
                    events[0]["target"]["kind"] = ["example"]
                elif mutation == "path":
                    events[0]["executable"] = str(directory / "different")
                elif mutation == "duplicate":
                    events.append(events[0])
                else:
                    events.pop()
                with self.assertRaises(RuntimeError):
                    controller.compiled_binaries("\n".join(json.dumps(event) for event in events).encode(), run)

    def test_missing_lock_is_recorded_as_a_failed_check(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            run = controller.Run(Path(temporary) / "evidence")
            with mock.patch.object(controller, "CRATE", Path(temporary)):
                self.assertIsNone(run.attempt("lockfile-freshness", lambda: controller.require_lock("4" * 64)))
            self.assertEqual(run.failures[0]["name"], "lockfile-freshness")
            self.assertTrue((run.state / "lockfile-freshness-failure.log").is_file())


class NativeHostContracts(unittest.TestCase):
    def test_explicit_hosts_bind_go_compiler_architecture_and_binary_suffix(self):
        self.assertEqual(len(controller.TARGETS), 6)
        for key, (host, architecture) in controller.TARGETS.items():
            with self.subTest(target=key), tempfile.TemporaryDirectory(prefix="verifier-host-test-") as temporary:
                run = controller.Run(Path(temporary) / "evidence", key)
                self.assertEqual(run.args.target, host)
                self.assertEqual(f"{run.args.goos}/{run.args.goarch}", key)
                self.assertEqual(run.args.runner_arch, architecture)
                self.assertEqual(run.executable_suffix, ".exe" if key.startswith("windows/") else "")

    def test_automatic_host_selection_rejects_unsupported_architecture(self):
        with mock.patch.object(controller.platform, "system", return_value="Linux"), mock.patch.object(
                controller.platform, "machine", return_value="riscv64"):
            with self.assertRaisesRegex(ValueError, "unsupported native verifier host"):
                controller.native_target()

    def test_windows_timeout_uses_owned_tree_cleanup_without_unix_signals(self):
        with tempfile.TemporaryDirectory(prefix="verifier-host-test-") as temporary:
            run = controller.Run(Path(temporary) / "evidence", "windows/arm64")
            child = object()
            with mock.patch.object(run, "stop") as stop, mock.patch.object(controller.os, "killpg", create=True) as killpg:
                run.terminate_replay(child)
            stop.assert_called_once_with(child)
            killpg.assert_not_called()


class TransportContracts(unittest.TestCase):
    cases = [{"id": name, "input": {"op": "fixture"}} for name in ("first", "second")]

    @contextlib.contextmanager
    def fixture_cleanup(self, directory):
        # Adopt a nested fixture only if its owning replay unexpectedly dies.
        libc = ctypes.CDLL(None, use_errno=True)
        libc.prctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]
        previous = ctypes.c_int()
        if libc.prctl(37, ctypes.addressof(previous), 0, 0, 0) or libc.prctl(36, 1, 0, 0, 0):
            raise OSError(ctypes.get_errno(), "cannot establish fixture subreaper")
        try:
            yield
        finally:
            marker = directory / "child.pid"
            if marker.is_file():
                pid = int(marker.read_text())
                try:
                    os.killpg(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                try:
                    os.waitpid(pid, 0)
                except ChildProcessError:
                    pass
            if libc.prctl(36, previous.value, 0, 0, 0):
                raise OSError(ctypes.get_errno(), "cannot restore fixture subreaper")

    def replay_fixture(self, directory, *, ignore_term=False):
        handler = "signal.SIG_IGN" if ignore_term else "lambda *_:(time.sleep(.15),sys.exit(23))"
        child_source = (f"#!{sys.executable}\nimport os,sys,json,time,signal\n"
                        f"signal.signal(signal.SIGTERM,{handler})\n"
                        f"with open({str(directory / 'child.pid')!r},'w') as stream:stream.write(str(os.getpid()))\n"
                        "sys.stdin.readline();print(json.dumps({'error':'','stdout':'kept','value':None}),flush=True)\n"
                        "sys.stdin.readline();sys.stderr.buffer.write(b'before cancellation\\xff');sys.stderr.flush();time.sleep(60)\n")
        wrapper = directory / "wrapper.py"
        wrapper.write_text(
            "import importlib.util,pathlib,sys\n"
            f"s=importlib.util.spec_from_file_location('q',{str(Path(reference.__file__))!r});q=importlib.util.module_from_spec(s);s.loader.exec_module(q)\n"
            f"q.ROOT=pathlib.Path({str(directory)!r})\n"
            "def fake_build(destination, **_):\n"
            f" p=destination/'fixture';p.write_text({child_source!r});p.chmod(0o700);return {{'binary':str(p),'receipt':{{'fixture_only':True}}}}\n"
            "q.build_go=fake_build\n"
            f"q.cases=lambda:{self.cases!r}\n"
            "q.main()\n", encoding="utf-8")
        return [sys.executable, "-B", str(wrapper), "--output", str(directory / "recording")]

    def test_crash_keeps_partial_observations_and_raw_stderr(self):
        source = ("import sys,json\n"
                  "sys.stdin.readline();print(json.dumps({'error':'second\\nfirst','stdout':'ok','value':None}),flush=True)\n"
                  "sys.stdin.readline();sys.stderr.buffer.write(b'panic\\x00\\xff');sys.stderr.flush();sys.exit(7)\n")
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            evidence = Path(temporary) / "candidate"
            with self.assertRaisesRegex(RuntimeError, "transport ended during second"):
                reference.invoke(transport(source), self.cases, evidence=evidence)
            observed = controller.read_records(evidence / "observations.partial.jsonl")
            self.assertEqual([row["id"] for row in observed], ["first"])
            self.assertEqual(observed[0]["reply"]["error"], "second\nfirst")
            self.assertEqual((evidence / "stderr.raw").read_bytes(), b"panic\x00\xff")
            receipt = json.loads((evidence / "transport.json").read_text())
            self.assertEqual(receipt["exit"], 7)
            self.assertEqual(receipt["observations"], 1)
            self.assertEqual(receipt["cleanup_errors"], [])
            self.assertIn("second", receipt["error"])

    def test_stderr_burst_is_drained_before_waiting_for_reply(self):
        source = ("import sys,json\nfor line in sys.stdin:\n"
                  " sys.stderr.buffer.write(b'\\xffpanic\\x00'*10000);sys.stderr.flush()\n"
                  " print(json.dumps({'error':'','stdout':'','value':None}),flush=True)\n")
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            evidence = Path(temporary) / "candidate"
            with self.assertRaisesRegex(RuntimeError, "transport final status=0"):
                reference.invoke(transport(source), self.cases, evidence=evidence, timeout=2)
            self.assertEqual(len(controller.read_records(evidence / "observations.partial.jsonl")), 2)
            self.assertEqual((evidence / "stderr.raw").read_bytes(), b"\xffpanic\x00" * 20000)
            self.assertEqual(json.loads((evidence / "transport.json").read_text())["cleanup_errors"], [])

    def test_failed_commands_keep_output_and_reap_owned_child(self):
        for source, timeout in (("import sys;print('partial',flush=True);print('diagnostic',file=sys.stderr,flush=True);sys.exit(9)", 2),
                                ("import sys,time;print('partial',flush=True);print('diagnostic',file=sys.stderr,flush=True);time.sleep(60)", 0.2)):
            with self.subTest(timeout=timeout), tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
                run = controller.Run(Path(temporary) / "evidence")
                launched = []
                real_popen = controller.subprocess.Popen
                def start(*args, **kwargs):
                    process = real_popen(*args, **kwargs)
                    launched.append(process)
                    return process
                with mock.patch.object(controller.subprocess, "Popen", side_effect=start):
                    self.assertIsNone(run.check("failing", transport(source), timeout=timeout))
                self.assertEqual(len(run.failures), 1)
                self.assertEqual((run.state / "failing.stdout.log").read_bytes(), b"partial" + os.linesep.encode())
                self.assertEqual((run.state / "failing.stderr.log").read_bytes(), b"diagnostic" + os.linesep.encode())
                applications = [child for child in launched if child.args == transport(source)]
                self.assertEqual(len(applications), 1)
                self.assertTrue(all(child.poll() is not None for child in launched))
                self.assertTrue(all(stream.closed for stream in (
                    applications[0].stdin, applications[0].stdout, applications[0].stderr)))

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux hosted process-session cancellation contract")
    def test_actual_replay_main_sigterm_unwinds_child_and_scratch(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary, self.fixture_cleanup(Path(temporary)):
            directory = Path(temporary)
            output = directory / "recording"
            process = subprocess.Popen(self.replay_fixture(directory),
                                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            try:
                marker = output / "original-1-transport/stderr.raw"
                deadline = time.monotonic() + 5
                while not marker.is_file() or marker.read_bytes() != b"before cancellation\xff":
                    if process.poll() is not None or time.monotonic() >= deadline:
                        self.fail("replay fixture did not reach the cancellation barrier")
                    time.sleep(0.01)
                child_pid = int((directory / "child.pid").read_text())
                process.send_signal(signal.SIGTERM)
                _, stderr = process.communicate(timeout=8)
                self.assertNotEqual(process.returncode, 0)
                self.assertIn(b"cancelled by signal", stderr)
                with self.assertRaises(ProcessLookupError):
                    os.kill(child_pid, 0)
                self.assertEqual(list((directory / ".tmp").iterdir()), [])
                evidence = output / "original-1-transport"
                self.assertEqual([row["id"] for row in controller.read_records(evidence / "observations.partial.jsonl")], ["first"])
                self.assertEqual((evidence / "stderr.raw").read_bytes(), b"before cancellation\xff")
                receipt = json.loads((evidence / "transport.json").read_text())
                self.assertEqual(receipt["exit"], 23)
                self.assertEqual(receipt["cleanup_errors"], [])
                self.assertIn("cancelled by signal", receipt["error"])
            finally:
                controller.NATIVE.Run.stop(process)
                for stream in (process.stdout, process.stderr):
                    stream.close()

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux hosted nested-session cancellation contract")
    def test_outer_timeout_waits_for_nested_term_ignoring_child_cleanup(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            directory = Path(temporary)
            run = controller.Run(directory / "evidence")
            with self.fixture_cleanup(directory):
                self.assertIsNone(run.check("nested", self.replay_fixture(directory, ignore_term=True), timeout=1))
                self.assertEqual(len(run.failures), 1)
                receipt = json.loads((directory / "recording/original-1-transport/transport.json").read_text())
                self.assertEqual(receipt["exit"], -signal.SIGKILL)
                self.assertEqual(receipt["observations"], 1)
                self.assertEqual(receipt["cleanup_errors"], [])
                with self.assertRaises(ProcessLookupError):
                    os.kill(receipt["pid"], 0)
                self.assertEqual(list((directory / ".tmp").iterdir()), [])
                self.assertIn(b"cancelled by signal", (run.state / "nested.stderr.log").read_bytes())


if __name__ == "__main__":
    unittest.main()
