"""Hermetic orchestration contracts; Python transports establish no Rust parity."""
from __future__ import annotations

import importlib.util
import contextlib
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
    def replay(self, directory):
        inputs = [{"id": f"case-{index}", "input": {"op": "fixture"}}
                  for index in range(controller.CASE_COUNT)]
        output = [{"id": row["id"], "reply": {"error": "second\nfirst", "value": None}, "requests": []}
                  for row in inputs]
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
            controller.write_json(directory / "stability.json", {"cases": len(output), "unstable": ["case-0"], "ordering_waivers": []})
            controller.write_json(directory / "diff.json", {"cases": len(output), "differences": [], "unstable_originals": ["case-0"]})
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
            controller.write_json(directory / "diff.json", {"cases": len(output), "differences": ["case-0"], "unstable_originals": []})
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


class CargoAttributionContracts(unittest.TestCase):
    def events(self, output):
        result = []
        for name in sorted(controller.BINARIES):
            path = output / name
            path.write_bytes(name.encode())
            result.append({"reason": "compiler-artifact", "manifest_path": str(controller.MANIFEST),
                           "target": {"name": name, "kind": ["bin"]}, "executable": str(path)})
        return result

    def test_actual_cargo_target_paths_are_retained_and_hashed(self):
        with tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
            output = Path(temporary) / "debug"
            output.mkdir()
            run = SimpleNamespace(output=output, state=Path(temporary))
            events = self.events(output)
            found = controller.compiled_binaries("\n".join(json.dumps(event) for event in events).encode(), run)
            self.assertEqual(set(found), controller.BINARIES)
            receipt = json.loads((run.state / "binaries.json").read_text())
            for name in controller.BINARIES:
                self.assertEqual(receipt[name]["sha256"], receipt[name]["retained_sha256"])
                self.assertEqual((run.state / "binaries" / name).read_bytes(), name.encode())

    def test_foreign_duplicate_and_missing_artifacts_fail(self):
        for mutation in ("manifest", "kind", "path", "duplicate", "missing"):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory(prefix="verifier-qualification-test-") as temporary:
                directory = Path(temporary)
                run = SimpleNamespace(output=directory, state=directory)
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
            "def fake_build(destination):\n"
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
                self.assertEqual((run.state / "failing.stdout.log").read_bytes(), b"partial\n")
                self.assertEqual((run.state / "failing.stderr.log").read_bytes(), b"diagnostic\n")
                self.assertEqual(len(launched), 1)
                self.assertIsNotNone(launched[0].poll())
                self.assertTrue(all(stream.closed for stream in (launched[0].stdin, launched[0].stdout, launched[0].stderr)))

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
