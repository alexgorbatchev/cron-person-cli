"""Reject incomplete work, hidden fallback and output changes before accepting timings."""

import importlib.util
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


SPEC = importlib.util.spec_from_file_location("capacity", Path(__file__).with_name("application-capacity.py"))
CAPACITY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CAPACITY)


class CapacityContracts(unittest.TestCase):
    @unittest.skipUnless(os.name == "posix", "native Linux application qualification signal contract")
    def test_controller_sigterm_reaps_measured_child_and_removes_fixture(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            program = root / "cancel.py"
            controller = Path(__file__).with_name("application-qualification.py").resolve()
            program.write_text("\n".join((
                "import importlib.util,os,pathlib,sys,tempfile,types",
                f"spec=importlib.util.spec_from_file_location('application',{str(controller)!r})",
                "app=importlib.util.module_from_spec(spec); spec.loader.exec_module(app)",
                "def qualify(state,tool):",
                " run=types.SimpleNamespace(stop=app.NATIVE.Run.stop)",
                " with tempfile.TemporaryDirectory(prefix='fixture-',dir=state) as fixture:",
                "  script=\"import os,pathlib,time; pathlib.Path('child.pid').write_text(str(os.getpid())); time.sleep(60)\"",
                "  app.CAPACITY.invoke(run,pathlib.Path(sys.executable),['-c',script],state,dict(os.environ,RUST_ANYTHING_FALLBACK_LOG=str(state/'fallback')))",
                " return []",
                "app.qualify=qualify",
                "raise SystemExit(app.main())",
                "")))
            child = subprocess.Popen([sys.executable, str(program), "--evidence", str(root), "--tool", str(program)],
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            measured_pid = None
            try:
                ready = root / "child.pid"
                deadline = time.monotonic() + 5
                while not ready.exists() or not ready.read_text():
                    self.assertIsNone(child.poll())
                    if time.monotonic() >= deadline:
                        self.fail("measured process never became ready")
                    time.sleep(0.01)
                measured_pid = int(ready.read_text())
                child.send_signal(signal.SIGTERM)
                _, stderr = child.communicate(timeout=5)
                self.assertNotEqual(child.returncode, 0)
                self.assertIn(b"qualification cancelled by signal", stderr)
                with self.assertRaises(ProcessLookupError):
                    os.kill(measured_pid, 0)
                self.assertFalse(list(root.glob("fixture-*")))
            finally:
                for identifier in (measured_pid, child.pid):
                    if identifier is not None:
                        try:
                            os.killpg(identifier, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                child.communicate(timeout=5)

    def test_complete_controller_restores_authorization_and_runs_both_processes(self):
        # These disposable protocol fixtures exercise orchestration only. Their
        # results establish no application compatibility or performance claim.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            programs = []
            for name in ("reference", "candidate"):
                program = root / name
                program.write_text(f"#!{sys.executable}\n" + "\n".join((
                    "import hashlib,json,os,pathlib,sys",
                    f"# {name}",
                    "if sys.argv[1:]==['--version']:",
                    " pathlib.Path(os.environ['RUST_ANYTHING_FALLBACK_LOG']).write_bytes(b''); print('fixture-version'); raise SystemExit(0)",
                    "args=sys.argv[1:]; state=pathlib.Path(args[1]); operation=args[4:]",
                    "if operation[0]=='allow':",
                    " project=pathlib.Path(operation[1]); data=(project/'.cronrc').read_bytes()",
                    " records=json.loads(state.read_text()) if state.exists() else []",
                    " if not any(record['dir']==str(project) for record in records):",
                    "  records.append(dict(dir=str(project),hash=hashlib.sha256(data).hexdigest()))",
                    " state.parent.mkdir(exist_ok=True); state.write_text(json.dumps(records))",
                    "if operation[0]!='hook': print('complete')",
                    "pathlib.Path(os.environ['RUST_ANYTHING_FALLBACK_LOG']).write_bytes(b'')",
                    "")))
                program.chmod(0o700)
                programs.append(program)
            run = SimpleNamespace(state=root / "evidence", env=dict(os.environ),
                                  stop=lambda child: child.wait(timeout=5))
            run.state.mkdir()
            with mock.patch.object(CAPACITY, "COUNTS", (1, 2)):
                result = CAPACITY.measure(run, *programs)
            self.assertTrue(result["complete"])
            self.assertEqual(len(result["results"]), 10)
            self.assertEqual(result["failures"], [])
            self.assertFalse(list(root.glob("application-capacity-*")))

    def test_missing_workload_and_partial_pairs_cannot_pass(self):
        rows = [{"directories": count, "operation": operation, "equal": True, "fallbacks": 0,
                 "seconds": {name: [0.1] * CAPACITY.REPETITIONS for name in ("go", "rust")}}
                for count in CAPACITY.COUNTS for operation in CAPACITY.OPERATIONS]
        CAPACITY.validate(rows)
        with self.assertRaisesRegex(ValueError, "every original workload"):
            CAPACITY.validate(rows[:-1])
        rows[0]["seconds"]["rust"].pop()
        with self.assertRaisesRegex(ValueError, "incomplete paired"):
            CAPACITY.validate(rows)

    def test_only_crontab_executable_identity_is_normalized(self):
        binaries = {"go": Path("/actual/go"), "rust": Path("/actual/rust")}
        go = (0, b"* * * * * '/actual/go' exec\n", b"")
        rust = (0, b"* * * * * '/actual/rust' exec\n", b"")
        with tempfile.TemporaryDirectory() as directory:
            evidence = Path(directory)
            CAPACITY.compare(go, rust, binaries, "crontab-show", evidence)
            with self.assertRaisesRegex(ValueError, "output differs"):
                CAPACITY.compare(go, (0, rust[1], b"skipped project\n"), binaries, "crontab-show", evidence)
            self.assertEqual((evidence / "rust.stderr").read_bytes(), b"skipped project\n")
            with self.assertRaisesRegex(ValueError, "output differs"):
                CAPACITY.compare(go, rust, binaries, "status", evidence)

    def test_real_child_must_create_empty_native_fallback_log(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            environment = dict(os.environ, RUST_ANYTHING_FALLBACK_LOG=str(root / "fallback"))
            run = SimpleNamespace(stop=lambda child: child.wait(timeout=5))
            script = "import os,pathlib; pathlib.Path(os.environ['RUST_ANYTHING_FALLBACK_LOG']).write_bytes(b'')"
            result, seconds = CAPACITY.invoke(run, Path(sys.executable), ["-c", script], root, environment, True)
            self.assertEqual(result, (0, b"", b""))
            self.assertGreater(seconds, 0)
            for script in ("pass", script.replace("b''", "b'fallback'")):
                with self.assertRaisesRegex(ValueError, "zero Go fallback"):
                    CAPACITY.invoke(run, Path(sys.executable), ["-c", script], root, environment, True)
            with self.assertRaisesRegex(ValueError, "invocation failed"):
                CAPACITY.invoke(run, Path(sys.executable), ["-c", "raise SystemExit(7)"], root, environment)


if __name__ == "__main__":
    unittest.main()
