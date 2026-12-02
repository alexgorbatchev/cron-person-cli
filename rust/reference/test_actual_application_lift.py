"""Offline rejection tests for the actual-project lift qualification contract."""

import copy
import ctypes
import importlib.util
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import unittest
from unittest import mock


SPEC = importlib.util.spec_from_file_location("actual_application_lift", Path(__file__).with_name("actual-application-lift.py"))
LIFT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(LIFT)


class AcceptanceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.arguments, cls.approvals = LIFT.frozen(LIFT.ROOT)

    def test_effective_go_environment_accepts_disabled_config_and_rejects_other_builds(self):
        # Exact native observation from the failed hosted identity probe.
        observed = {"CGO_ENABLED": "1", "GOARCH": "amd64", "GOENV": "", "GOEXPERIMENT": "",
                    "GOFLAGS": "", "GOHOSTARCH": "amd64", "GOHOSTOS": "linux", "GOOS": "linux",
                    "GOTOOLCHAIN": "local", "GOVERSION": "go1.26.11"}
        LIFT.validate_go_environment(observed, ["go1.26.11"])
        self.assertEqual(LIFT.environment()["GOENV"], "off")
        for key, wrong in {"CGO_ENABLED": "0", "GOARCH": "arm64", "GOENV": "/tmp/go-env",
                           "GOEXPERIMENT": "newinliner", "GOFLAGS": "-trimpath", "GOHOSTARCH": "arm64",
                           "GOHOSTOS": "darwin", "GOOS": "windows", "GOTOOLCHAIN": "auto",
                           "GOVERSION": "go1.26.2"}.items():
            with self.subTest(field=key), self.assertRaises(ValueError):
                LIFT.validate_go_environment(observed | {key: wrong}, ["go1.26.11"])
        for key in observed:
            missing = observed.copy()
            del missing[key]
            with self.subTest(missing=key), self.assertRaises(ValueError):
                LIFT.validate_go_environment(missing, ["go1.26.11"])
        for versions in ([], ["go1.26.2"], ["go1.26.11", "go1.26.11"]):
            with self.subTest(versions=versions), self.assertRaises(ValueError):
                LIFT.validate_go_environment(observed, versions)

    def result(self, native=True, fallback="zero"):
        return {"build": ["/actual/cargo/recorded_cli", "/actual/cron-person"],
                "total": 556, "passed": 538 if native else 556, "skipped": 0,
                "failures": copy.deepcopy(list(self.approvals.values())) if native else [],
                "fallback": {"cases": 0, "total": 556, "rate": 0.0, "names": []} if fallback == "zero" else None,
                "report": "/owned/rust/app-cases/replay-report.md"}

    def test_stage_routes_test_oracles_outside_the_lift_without_enabling_runtime_fallback(self):
        with tempfile.TemporaryDirectory(prefix="lift-reference-contract-") as directory:
            root = Path(directory)
            source, evidence = root / "source", root / "evidence"
            source.mkdir()
            evidence.mkdir()
            (source / "go.mod").write_text("module actual-reference\n")
            qualification = LIFT.Qualification(evidence, root / "work", root / "tool")
            qualification.env["CRON_PERSON_GO_REFERENCE"] = str(root / "absent-runtime-reference")
            with (mock.patch.object(LIFT, "ROOT", source),
                  mock.patch.object(qualification.run, "command", return_value=b"go.mod\0"),
                  mock.patch.object(LIFT, "frozen", return_value=({}, {})),
                  mock.patch.object(LIFT, "binding", return_value={}),
                  mock.patch.object(LIFT, "closure", return_value=[])):
                qualification.stage()
            self.assertEqual(qualification.env["CRON_PERSON_TEST_REFERENCE_ROOT"], str(qualification.project))
            self.assertEqual(qualification.run.environment["CRON_PERSON_TEST_REFERENCE_ROOT"], str(qualification.project))
            self.assertEqual(qualification.env["CRON_PERSON_GO_REFERENCE"], str(root / "absent-runtime-reference"))
            self.assertTrue((qualification.project / ".tmp").is_dir())
            self.assertEqual((qualification.project / "go.mod").read_bytes(), (source / "go.mod").read_bytes())

    def check(self, value, native=True, fallback="zero"):
        return LIFT.validate_raw(value, self.arguments, self.approvals, native, fallback)

    def test_fresh_originals_keep_frozen_bytes_and_both_generated_receipts(self):
        for behavior in ("same", "changed", "failed"):
            with self.subTest(behavior=behavior), tempfile.TemporaryDirectory(prefix="lift-original-contract-") as directory:
                root = Path(directory)
                evidence = root / "evidence"
                evidence.mkdir()
                qualification = LIFT.Qualification(evidence, root / "work", root / "tool")
                crate = qualification.project / "rust/display-rs"
                crate.mkdir(parents=True)
                frozen = b'{"fn":"Value","args":["raw\\ninput"],"ok":"original"}\n'
                (crate / "cases.jsonl").write_bytes(frozen)
                (crate / "recorded-from.json").write_text('{"old":true}')
                calls = []

                def record(name, argv, timeout):
                    calls.append(name)
                    supplied = json.loads(Path(argv[-1]).read_bytes())
                    self.assertEqual(supplied, {"fn": "Value", "args": ["raw\ninput"]})
                    self.assertEqual(argv[1:5], ["record", crate, "--count", "0"])
                    (crate / "cases.jsonl").write_bytes(frozen if behavior == "same" else frozen.replace(b'original', b'changed'))
                    (crate / "recorded-from.json").write_text(json.dumps({"actual_call": len(calls)}))
                    if behavior == "failed":
                        raise RuntimeError("actual recorder failed")

                with mock.patch.object(qualification.run, "command", side_effect=record):
                    if behavior == "same":
                        qualification.refresh_originals(("display",))
                    else:
                        with self.assertRaises((RuntimeError, ValueError)):
                            qualification.refresh_originals(("display",))
                retained = evidence / "fresh-originals-display"
                self.assertEqual((retained / "frozen-cases.jsonl").read_bytes(), frozen)
                self.assertEqual(json.loads((retained / "original-1-recorded-from.json").read_bytes()), {"actual_call": 1})
                self.assertEqual((retained / "verified.json").exists(), behavior == "same")
                self.assertEqual(len(calls), 1 if behavior == "failed" else 2)
                if behavior != "failed":
                    self.assertEqual(json.loads((retained / "original-2-recorded-from.json").read_bytes()), {"actual_call": 2})

    def test_real_frozen_manifest_and_exact_approval_envelopes(self):
        self.assertEqual(len(self.arguments), 556)
        self.assertEqual(len(self.approvals), 18)
        self.assertEqual(set(self.check(self.result())), set(self.approvals))
        self.assertEqual(self.check(self.result(False, "absent"), False, "absent"), [])

    def test_partial_missing_skipped_and_fake_counts_fail(self):
        for update in ({"total": 555}, {"total": True}, {"passed": 556}, {"passed": 537},
                       {"skipped": 1}, {"failures": []}, {"failures": None}, {"build": []},
                       {"report": ""}, {"unexpected_field": True}):
            with self.subTest(update=update), self.assertRaises(ValueError):
                self.check(self.result() | update)
        for key in self.result():
            value = self.result()
            del value[key]
            with self.subTest(missing=key), self.assertRaises(ValueError):
                self.check(value)

    def test_original_go_cannot_use_even_one_native_approval(self):
        value = self.result(False, "absent")
        value["passed"] -= 1
        value["failures"] = [next(iter(self.approvals.values()))]
        with self.assertRaises(ValueError):
            self.check(value, False, "absent")

    def test_stale_extra_and_duplicate_approvals_fail(self):
        for operation in ("missing", "extra", "duplicate", "unknown"):
            value = self.result()
            if operation == "missing":
                value["failures"].pop()
            elif operation == "extra":
                value["failures"].append(copy.deepcopy(value["failures"][0]))
            elif operation == "duplicate":
                value["failures"][-1] = copy.deepcopy(value["failures"][0])
            else:
                value["failures"][0]["case"] = "invented-waiver"
            with self.subTest(operation=operation), self.assertRaises(ValueError):
                self.check(value)

    def test_full_argv_fields_details_and_problem_order_are_binding(self):
        mutations = (
            lambda failure: failure["args"].reverse(),
            lambda failure: failure["args"].append("--new-flag"),
            lambda failure: failure["problems"][0].update(field="stdout"),
            lambda failure: failure["problems"][0].update(detail="same diagnostic category"),
            lambda failure: failure.update(reason="not part of raw envelope"),
        )
        for mutate in mutations:
            value = self.result()
            mutate(value["failures"][0])
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                self.check(value)
        approvals = copy.deepcopy(self.approvals)
        first = next(iter(approvals))
        approvals[first]["problems"].append({"field": "status", "detail": "exact second problem"})
        value = self.result()
        value["failures"][0] = copy.deepcopy(approvals[first])
        LIFT.validate_raw(value, self.arguments, approvals, True, "zero")
        value["failures"][0]["problems"].reverse()
        with self.assertRaises(ValueError):
            LIFT.validate_raw(value, self.arguments, approvals, True, "zero")

    def test_zero_fallback_is_a_complete_observation(self):
        for observed in (None, {}, {"cases": 0}, {"cases": False, "total": 556, "rate": 0, "names": []},
                         {"cases": 0, "total": 555, "rate": 0, "names": []},
                         {"cases": 1, "total": 556, "rate": 1 / 556, "names": ["exec"]},
                         {"cases": 0, "total": 556, "rate": 0, "names": ["hidden"]},
                         {"cases": 0, "total": 556, "rate": False, "names": []}):
            with self.subTest(observed=observed), self.assertRaises(ValueError):
                self.check(self.result() | {"fallback": observed})
        self.check(self.result(fallback="absent"), fallback="absent")
        with self.assertRaises(ValueError):
            self.check(self.result(), fallback="absent")

    def test_tool_receipt_cannot_launder_raw_failures_or_hashes(self):
        raw = self.result()
        names = self.check(raw)
        valid = {"schema": "rust-anything/replay-acceptance@1", "corpus_sha256": LIFT.CORPUS_SHA,
                 "approvals_sha256": LIFT.POLICY_SHA, "total": 556, "raw_passed": 538, "accepted": names}
        LIFT.validate_acceptance(valid, raw, names)
        for update in ({"corpus_sha256": "0" * 64}, {"approvals_sha256": "0" * 64},
                       {"raw_passed": 556}, {"total": 555}, {"accepted": names[:-1]},
                       {"accepted": list(reversed(names))}, {"skipped": 0}):
            with self.subTest(update=update), self.assertRaises(ValueError):
                LIFT.validate_acceptance(valid | update, raw, names)

    def test_binding_rejects_stale_source_hash(self):
        # The real contract is deliberately checked by the hosted controller.
        # A concurrent fixture repair must not redefine this unit's precondition.
        manifest = json.loads((LIFT.ROOT / "rust/app/rust-anything-replay.json").read_bytes())
        declared = {LIFT.ROOT / "rust/app" / name: expected for name, expected in manifest["sources"].items()}
        original_digest = LIFT.digest

        def valid(path):
            return declared[path] if path in declared else original_digest(path)

        with mock.patch.object(LIFT, "digest", side_effect=valid):
            self.assertEqual(len(LIFT.binding(LIFT.ROOT)["sources"]), 5)
        with mock.patch.object(LIFT, "digest", side_effect=lambda path: "0" * 64 if path.name == "recorded_cli.rs" else valid(path)):
            with self.assertRaisesRegex(ValueError, "stale typed"):
                LIFT.binding(LIFT.ROOT)

    def test_report_only_exclusion_does_not_hide_nested_bytes_or_symlinks(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-contract-") as name:
            directory = Path(name)
            (directory / "a").write_bytes(b"x")
            initial = LIFT.corpus_digest(directory)
            (directory / "replay-report.md").write_text("mutable generated report")
            self.assertEqual(LIFT.corpus_digest(directory), initial)
            (directory / "nested").mkdir()
            (directory / "nested/replay-report.md").write_text("recorded bytes")
            self.assertNotEqual(LIFT.corpus_digest(directory), initial)
            (directory / "escape").symlink_to(directory / "a")
            with self.assertRaises(ValueError):
                LIFT.corpus_digest(directory)

    def test_native_suite_requires_actual_unfiltered_execution_and_corpus_marker(self):
        summary = b"test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        LIFT.test_summary(LIFT.PERSISTENT_MARKER.encode() + b"\n" + summary, persistent=True)
        for data in (summary, b"0 tests", LIFT.PERSISTENT_MARKER.encode(),
                     LIFT.PERSISTENT_MARKER.encode() + summary.replace(b"0 ignored", b"1 ignored"),
                     LIFT.PERSISTENT_MARKER.encode() + summary.replace(b"0 filtered", b"2 filtered"),
                     LIFT.PERSISTENT_MARKER.encode() + summary.replace(b"14 passed", b"1 passed")):
            with self.subTest(data=data), self.assertRaises(ValueError):
                LIFT.test_summary(data, persistent=True)

    def test_existing_executable_inspector_loads_with_its_dataclass_types(self):
        module = LIFT.load_module("actual_lift_inspector_test", LIFT.ROOT / "scripts/rust_release.py")
        with self.assertRaises(module.ReleaseError):
            module.object_target(b"not an executable")

    def test_whole_closure_checks_cannot_be_missing_duplicated_or_skipped(self):
        checks = [{"name": f"{name}: {check}", "mark": "pass"} for name in ("rust/app", "real-dependency")
                  for check in ("fmt", "clippy", "cargo test", "unsafe")]
        LIFT.validate_checks(checks + [{"name": "uninstalled foreign target", "mark": "skip"}], ("rust/app", "real-dependency"))
        for changed in (checks[:-1], checks + [checks[0]], checks[:-1] + [checks[-1] | {"mark": "skip"}],
                        checks + [{"name": "actual failed check", "mark": "fail"}]):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                LIFT.validate_checks(changed, ("rust/app", "real-dependency"))

    def test_hostile_probe_requires_real_failure_liveness_and_owned_cleanup(self):
        state = {"tool_exit": 1, "driver_result_present": False, "fixture_retained": True,
                 "group_gone": True, "adopted_reaped": True, "target_signal": signal.SIGKILL,
                 "controller_killed_survivor": False, "alive_after_12": True, "pid": 17171,
                 "supervisor": {"schema": "rust-anything/fixture-supervisor@1", "grace_ns": 12_000_000_000,
                                "term_to_kill_ns": 12_000_100_000, "term_sent": True, "kill_sent": True},
                 "term_receipt": {"schema": "actual-application-lift/hostile-term@1", "pid": 17171, "signal": 15}}
        LIFT.validate_hard_kill(state, LIFT.HARD_OUT, LIFT.HARD_ERR)
        for update in ({"tool_exit": 0}, {"driver_result_present": True}, {"fixture_retained": False},
                       {"group_gone": False}, {"adopted_reaped": False}, {"target_signal": signal.SIGTERM},
                       {"controller_killed_survivor": True}, {"alive_after_12": False}):
            with self.subTest(update=update), self.assertRaises(ValueError):
                LIFT.validate_hard_kill(state | update, LIFT.HARD_OUT, LIFT.HARD_ERR)
        for out, err in ((b"", LIFT.HARD_ERR), (LIFT.HARD_OUT, b""), (LIFT.HARD_OUT[:-1], LIFT.HARD_ERR),
                         (LIFT.HARD_OUT.decode("utf-8", "replace").encode(), LIFT.HARD_ERR)):
            with self.subTest(out=out, err=err), self.assertRaises(ValueError):
                LIFT.validate_hard_kill(state, out, err)
        # Startup liveness remains true even when a shortened TERM grace would
        # have left enough total runtime to write the startup+12 marker.
        for update in ({"schema": "invented"}, {"grace_ns": 11_500_000_000}, {"grace_ns": True},
                       {"term_to_kill_ns": 11_999_999_999}, {"term_to_kill_ns": 11_500_000_000},
                       {"term_to_kill_ns": True}, {"term_to_kill_ns": None}, {"term_to_kill_ns": "12000000000"},
                       {"term_to_kill_ns": 12_000_000_000.0}, {"term_sent": False}, {"kill_sent": 1}):
            with self.subTest(supervisor=update), self.assertRaises(ValueError):
                LIFT.validate_hard_kill(state | {"supervisor": state["supervisor"] | update}, LIFT.HARD_OUT, LIFT.HARD_ERR)
        for key in ("supervisor", "term_receipt"):
            changed = state.copy()
            del changed[key]
            with self.subTest(missing=key), self.assertRaises(ValueError):
                LIFT.validate_hard_kill(changed, LIFT.HARD_OUT, LIFT.HARD_ERR)
        for update in ({"schema": "invented"}, {"pid": 17172}, {"signal": 2}, {"signal": True}):
            with self.subTest(term=update), self.assertRaises(ValueError):
                LIFT.validate_hard_kill(state | {"term_receipt": state["term_receipt"] | update}, LIFT.HARD_OUT, LIFT.HARD_ERR)

    def test_frontend_compile_inputs_follow_current_bundle_names(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-assets-") as name:
            root = Path(name)
            directory = root / "cmd/cron-person/dashboard-assets"
            directory.mkdir(parents=True)
            with self.assertRaisesRegex(ValueError, "index is absent"):
                LIFT.source_inputs(root)
            for path in ("index.html", "chunk-new.js", "chunk-new.css", "nested/extra.js"):
                asset = directory / path
                asset.parent.mkdir(parents=True, exist_ok=True)
                asset.write_bytes(b"frontend")
            inputs = LIFT.source_inputs(root)
            self.assertIn("cmd/cron-person/dashboard-assets/chunk-new.js", inputs)
            self.assertIn("cmd/cron-person/dashboard-assets/chunk-new.css", inputs)
            self.assertIn("cmd/cron-person/dashboard-assets/nested/extra.js", inputs)
            (directory / "chunk-new.js").unlink()
            self.assertNotIn("cmd/cron-person/dashboard-assets/chunk-new.js", LIFT.source_inputs(root))

    def test_lifted_archive_preserves_all_external_compile_inputs(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-inputs-") as name:
            root = Path(name)
            project, evidence = root / "project", root / "evidence"
            evidence.mkdir()
            expected = {}
            for index, path in enumerate(LIFT.SOURCE_INPUTS):
                source = project / path
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_bytes(bytes([index, 0, 255]) + path.encode())
                expected[path] = LIFT.digest(source)
            (project / "rust/app").mkdir()
            (project / "rust/app/Cargo.toml").write_text('[package]\nname="actual-app"\n')
            (project / "rust/app-cases").mkdir()
            (project / "rust/DECISIONS.md").write_text("retained decision")
            qualification = LIFT.Qualification.__new__(LIFT.Qualification)
            qualification.project, qualification.evidence, qualification.before = project, evidence, expected
            with mock.patch.object(LIFT, "closure", return_value=[project / "rust/app"]):
                result = qualification.lifted_source()
            destination = evidence / "lifted-source"
            self.assertEqual(set(result["sourceInputs"]), set(LIFT.SOURCE_INPUTS))
            manifest = json.loads((destination / "qualified-source-files.json").read_bytes())
            self.assertEqual(json.loads((destination / "qualified-source-inputs.json").read_bytes()), result["sourceInputs"])
            self.assertEqual(LIFT.digest(destination / "qualified-source-inputs.json"), result["sourceInputs_sha256"])
            for path, before in expected.items():
                self.assertEqual((destination / path).read_bytes(), (project / path).read_bytes())
                self.assertEqual(manifest[path], before)
                self.assertEqual(result["sourceInputs"][path], {"before_sha256": before, "after_sha256": before,
                                                               "export_sha256": before})

    def test_compile_input_export_rejects_missing_changed_linked_or_corrupted_bytes(self):
        for defect in ("inventory", "missing", "changed", "linked", "corrupt-export", "occupied"):
            with self.subTest(defect=defect), tempfile.TemporaryDirectory(prefix="actual-lift-input-reject-") as name:
                root = Path(name)
                project, destination = root / "project", root / "export"
                before = {}
                for path in LIFT.SOURCE_INPUTS:
                    source = project / path
                    source.parent.mkdir(parents=True, exist_ok=True)
                    source.write_bytes(b"original\x00\xff")
                    before[path] = LIFT.digest(source)
                first = LIFT.SOURCE_INPUTS[0]
                source = project / first
                if defect == "inventory":
                    del before[first]
                elif defect == "missing":
                    source.unlink()
                elif defect == "changed":
                    source.write_bytes(b"changed")
                elif defect == "linked":
                    source.parent.rename(source.parent.with_name("real-assets"))
                    source.parent.symlink_to(source.parent.with_name("real-assets"), target_is_directory=True)
                elif defect == "occupied":
                    target = destination / first
                    target.parent.mkdir(parents=True)
                    target.write_bytes(b"foreign")
                copier = LIFT.shutil.copyfileobj
                if defect == "corrupt-export":
                    copier = lambda _source, output: output.write(b"corrupted")
                with mock.patch.object(LIFT.shutil, "copyfileobj", side_effect=copier):
                    with self.assertRaises((ValueError, FileExistsError)):
                        LIFT.export_source_inputs(project, destination, before)
                if defect == "occupied":
                    self.assertEqual((destination / first).read_bytes(), b"foreign")

    def test_cargo_requires_actual_target_manifest_and_unique_executable(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-artifact-") as name:
            root = Path(name)
            manifest = root / "Cargo.toml"
            manifest.write_text('[package]\nname="test"\n')
            binary = root / "cron-person"
            binary.write_bytes(b"not executed")
            value = {"reason": "compiler-artifact", "target": {"name": "cron-person", "kind": ["bin"]},
                     "manifest_path": str(manifest), "executable": str(binary)}
            encoded = json.dumps(value).encode()
            self.assertEqual(LIFT.cargo_artifact(encoded, manifest, "cron-person", "bin"), binary)
            foreign = value | {"manifest_path": str(root / "foreign/Cargo.toml")}
            for data in (b"{}", json.dumps(foreign).encode(), encoded + b"\n" + json.dumps(value | {"executable": str(root / "other")}).encode()):
                with self.subTest(data=data), self.assertRaises(ValueError):
                    LIFT.cargo_artifact(data, manifest, "cron-person", "bin")


class HostileReaperTests(unittest.TestCase):
    def test_reaps_only_the_exact_adopted_receipt_during_tool_execution(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-reaper-") as name:
            root = Path(name)
            capture = root / "rust-anything-app-run-17171-0/capture"
            capture.mkdir(parents=True)
            source = capture / "hostile-process.json"
            reaper = LIFT.HostileReaper(root)
            with mock.patch.object(LIFT.os, "waitpid", side_effect=[ChildProcessError(), (0, 0), (18181, signal.SIGKILL)]) as wait:
                reaper.poll(17172)  # A foreign sandbox is never consulted.
                source.write_text('{"pid":')
                reaper.poll(17171)  # A partially written receipt is retried.
                wait.assert_not_called()
                source.write_text(json.dumps({"pid": 18181, "pgid": 19191, "started": 1.0}))
                reaper.poll(17171)
                reaper.poll(17171)
                reaper.poll(17171)
                reaper.poll(17171)  # Never wait again after releasing the PID.
            self.assertEqual(reaper.reaped, (18181, signal.SIGKILL))
            self.assertEqual(wait.call_args_list, [mock.call(18181, os.WNOHANG)] * 3)

    def test_rejects_foreign_or_changed_process_identity(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-reaper-identity-") as name:
            root = Path(name)
            capture = root / "rust-anything-app-run-17171-0/capture"
            capture.mkdir(parents=True)
            source = capture / "hostile-process.json"
            good = {"pid": 18181, "pgid": 19191, "started": 1.0}
            with mock.patch.object(LIFT.os, "waitpid", return_value=(0, 0)) as wait:
                for change in ({"pid": True}, {"pgid": 1}, {"pid": os.getpid()},
                               {"pid": 17171}, {"pgid": os.getpgrp()}, {"pgid": 17171}, {"pgid": 18181}):
                    source.write_text(json.dumps(good | change))
                    with self.subTest(change=change), self.assertRaises(ValueError):
                        LIFT.HostileReaper(root).poll(17171)
                wait.assert_not_called()
                source.write_text(json.dumps(good))
                reaper = LIFT.HostileReaper(root)
                reaper.poll(17171)
                source.write_text(json.dumps(good | {"pid": 18182}))
                with self.assertRaises(ValueError):
                    reaper.poll(17171)
                self.assertEqual(wait.call_count, 1)

    @unittest.skipUnless(sys.platform == "linux", "actual subreaper ownership is Linux-specific")
    def test_real_orphan_is_reaped_before_tool_verifies_its_group(self):
        libc = ctypes.CDLL(None, use_errno=True)
        previous = ctypes.c_int()
        self.assertEqual(libc.prctl(37, ctypes.byref(previous), 0, 0, 0), 0)
        self.assertEqual(libc.prctl(36, 1, 0, 0, 0), 0)
        reaper = None
        try:
            with tempfile.TemporaryDirectory(prefix="actual-lift-adoption-") as name:
                root = Path(name)
                reaper = LIFT.HostileReaper(root)
                target = ("import json,os,time;from pathlib import Path;"
                          "Path(os.environ['ADOPTION_CAPTURE']).write_text(json.dumps("
                          "{'pid':os.getpid(),'pgid':os.getpgrp(),'started':time.monotonic()}));"
                          "time.sleep(.1);os._exit(7)")
                driver = f"import os,subprocess,sys;subprocess.Popen([sys.executable,'-c',{target!r}]);os._exit(0)"
                tool = ("import os,subprocess,sys,time;from pathlib import Path\n"
                        f"capture=Path({name!r})/f'rust-anything-app-run-{{os.getpid()}}-0'/'capture'\n"
                        "capture.mkdir(parents=True)\n"
                        "env=dict(os.environ,ADOPTION_CAPTURE=str(capture/'hostile-process.json'))\n"
                        f"driver=subprocess.Popen([sys.executable,'-c',{driver!r}],env=env,start_new_session=True)\n"
                        "group=driver.pid\ndriver.wait(timeout=3)\n"
                        "deadline=time.monotonic()+3\n"
                        "while time.monotonic()<deadline:\n"
                        " try: os.killpg(group,0)\n"
                        " except ProcessLookupError: print('adopted group gone');sys.exit(0)\n"
                        " time.sleep(.01)\n"
                        "sys.exit(3)\n")
                runner = LIFT.Run(root, root, dict(os.environ))
                output = runner.command("adoption", [sys.executable, "-B", "-c", tool], timeout=5, poll=reaper.poll)
                self.assertEqual(output, b"adopted group gone\n")
                self.assertIsNotNone(reaper.reaped)
                self.assertTrue(os.WIFEXITED(reaper.reaped[1]))
                self.assertEqual(os.WEXITSTATUS(reaper.reaped[1]), 7)
        finally:
            if reaper is not None and reaper.process is not None and reaper.reaped is None:
                pid = reaper.process["pid"]
                try:
                    observed, _status = os.waitpid(pid, os.WNOHANG)
                    if observed == 0:
                        os.kill(pid, signal.SIGKILL)
                        os.waitpid(pid, 0)
                except ChildProcessError:
                    pass
            self.assertEqual(libc.prctl(36, previous.value, 0, 0, 0), 0)


class OwnershipTests(unittest.TestCase):
    def exercise(self, mode):
        clock = [0.0]
        events = []
        with tempfile.TemporaryDirectory(prefix="actual-lift-owner-") as name:
            directory = Path(name)
            runner = LIFT.Run(directory, directory, {})

            class Child:
                pid = 17171

                def __init__(self, argv, **kwargs):
                    events.append("spawn")
                    kwargs["stdout"].write(b"actual partial stdout\n")
                    kwargs["stderr"].write(b"actual partial stderr\n")

                def wait(self, timeout):
                    events.append("reap")
                    return -signal.SIGKILL if mode != "success" else 0

            def observe(*_args):
                events.append("observe-unreaped")
                if mode == "cancel":
                    runner.requested = signal.SIGTERM
                    return None
                return object() if mode in {"success", "cancel-at-kill"} else None

            def sleep(seconds):
                clock[0] += seconds

            def send(pid, number):
                self.assertEqual(pid, Child.pid)
                events.append((number, clock[0]))
                if mode == "cancel-at-kill" and number == signal.SIGKILL:
                    runner.requested = signal.SIGINT

            with mock.patch.object(LIFT.subprocess, "Popen", Child), mock.patch.object(LIFT.os, "waitid", side_effect=observe), \
                    mock.patch.object(LIFT.os, "killpg", side_effect=send), mock.patch.object(LIFT.time, "monotonic", side_effect=lambda: clock[0]), \
                    mock.patch.object(LIFT.time, "sleep", side_effect=sleep):
                if mode == "success":
                    self.assertEqual(runner.command("probe", ["never-executed"], timeout=.1), b"actual partial stdout\n")
                else:
                    with self.assertRaises(LIFT.Cancelled if "cancel" in mode else TimeoutError):
                        runner.command("probe", ["never-executed"], timeout=.1)
            self.assertEqual((directory / "probe.stdout.log").read_bytes(), b"actual partial stdout\n")
            self.assertEqual((directory / "probe.stderr.log").read_bytes(), b"actual partial stderr\n")
            row = json.loads((directory / "commands.jsonl").read_text())
            self.assertTrue(row["group_kill_before_reap"])
            self.assertEqual(row["stdout"]["sha256"], LIFT.sha(b"actual partial stdout\n"))
            kill_index = next(index for index, event in enumerate(events) if isinstance(event, tuple) and event[0] == signal.SIGKILL)
            self.assertLess(kill_index, events.index("reap"))
            if mode in {"cancel", "timeout"}:
                term = next(event[1] for event in events if isinstance(event, tuple) and event[0] == signal.SIGTERM)
                kill = events[kill_index][1]
                self.assertGreaterEqual(kill - term, 12)

    def test_success_kills_descendants_before_reaping_leader(self):
        self.exercise("success")

    def test_timeout_preserves_raw_prefix_and_full_grace(self):
        self.exercise("timeout")

    def test_cancellation_preserves_failure_and_full_grace(self):
        self.exercise("cancel")

    def test_cancellation_during_success_cleanup_cannot_be_accepted(self):
        self.exercise("cancel-at-kill")

    def test_no_foreign_log_overwrite_and_pending_cancellation_prevents_launch(self):
        with tempfile.TemporaryDirectory(prefix="actual-lift-exclusive-") as name:
            directory = Path(name)
            (directory / "foreign.stdout.log").write_bytes(b"original evidence")
            runner = LIFT.Run(directory, directory, {})
            with mock.patch.object(LIFT.subprocess, "Popen") as spawn:
                with self.assertRaises(FileExistsError):
                    runner.command("foreign", ["must-not-launch"])
                runner.requested = signal.SIGTERM
                with self.assertRaises(LIFT.Cancelled):
                    runner.command("pending", ["must-not-launch"])
                spawn.assert_not_called()
            self.assertEqual((directory / "foreign.stdout.log").read_bytes(), b"original evidence")


if __name__ == "__main__":
    unittest.main()
