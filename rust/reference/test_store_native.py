"""Real syscall contracts for the Linux native-store fault fixture."""
import errno
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
import unittest


SYNC_PROCESS = textwrap.dedent("""
    import json
    import os
    from pathlib import Path
    import sys
    import threading

    directory = Path(sys.argv[1])
    observed = {}

    def sync_staging():
        observed["staging_thread"] = threading.get_native_id()
        try:
            with (directory / "allowed.json.123.tmp").open("wb") as staging:
                staging.write(b"complete store contents")
                staging.flush()
                os.fsync(staging.fileno())
            observed["staging_error"] = None
        except OSError as error:
            observed["staging_error"] = error.errno

    if sys.argv[2] == "threaded":
        worker = threading.Thread(target=sync_staging)
        worker.start()
        worker.join()
    else:
        sync_staging()

    observed["directory_thread"] = threading.get_native_id()
    descriptor = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        try:
            os.fsync(descriptor)
            observed["directory_error"] = None
        except OSError as error:
            observed["directory_error"] = error.errno
    finally:
        os.close(descriptor)
    print(json.dumps(observed))
""")


@unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("strace"),
                     "Linux strace syscall injection")
class DirectorySyncInjectionTests(unittest.TestCase):
    def observe(self, *, threaded, scoped, error="EIO", when=1):
        with tempfile.TemporaryDirectory(prefix="store-fsync-contract-") as name:
            root = Path(name)
            directory = root / "state"
            directory.mkdir()
            trace = root / "syscalls.trace"
            command = ["strace", "--kill-on-exit", "-qq", "-f", "-yy", "-o", str(trace),
                       "-e", "trace=fsync", "-e", f"inject=fsync:error={error}:when={when}"]
            if scoped:
                command += ["-P", str(directory)]
            command += ["--", sys.executable, "-c", SYNC_PROCESS, str(directory),
                        "threaded" if threaded else "single"]
            child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                     start_new_session=True)
            try:
                stdout, stderr = child.communicate(timeout=5)
                self.assertEqual(child.returncode, 0, stderr.decode(errors="replace"))
                observed = json.loads(stdout)
                rows = trace.read_text().splitlines()
                injected = [row for row in rows if "fsync(" in row and "(INJECTED)" in row]
                self.assertEqual(observed["staging_thread"] != observed["directory_thread"], threaded)
                self.assertEqual(observed["staging_error"], None)
                self.assertEqual((directory / "allowed.json.123.tmp").read_bytes(),
                                 b"complete store contents")
                if scoped:
                    self.assertEqual(len(injected), 1, rows)
                    self.assertIn(f"<{directory}>", injected[0])
                    self.assertIn(f"= -1 {error}", injected[0])
                else:
                    self.assertEqual(injected, [], rows)
                return observed
            finally:
                # Kill the whole owned group even if strace exited before its tracee.
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.communicate(timeout=5)

    def test_second_fsync_counter_misses_a_directory_on_another_thread(self):
        observed = self.observe(threaded=True, scoped=False, when=2)
        self.assertIsNone(observed["directory_error"])

    def test_directory_filter_injects_eio_without_touching_staging(self):
        for threaded in (False, True):
            with self.subTest(threaded=threaded):
                observed = self.observe(threaded=threaded, scoped=True)
                self.assertEqual(observed["directory_error"], errno.EIO)

    def test_directory_filter_really_injects_each_unsupported_errno(self):
        for error in ("EINVAL", "EOPNOTSUPP"):
            with self.subTest(error=error):
                observed = self.observe(threaded=True, scoped=True, error=error)
                self.assertEqual(observed["directory_error"], getattr(errno, error))


if __name__ == "__main__":
    unittest.main()
