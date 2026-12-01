"""Capture actual before/after replay-tool help in equally sized Linux PTYs."""

import argparse
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import termios
import time

ROOT = Path(__file__).resolve().parents[2]


def capture(argv, destination, columns, rows):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
    environment = os.environ | {"TERM": "xterm-256color", "COLUMNS": str(columns), "LINES": str(rows)}
    environment.pop("NO_COLOR", None)
    output = bytearray()
    child = None
    try:
        child = subprocess.Popen(argv, stdin=slave, stdout=slave, stderr=slave,
                                 env=environment, start_new_session=True)
        os.close(slave)
        slave = None
        deadline = time.monotonic() + 15
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("terminal help capture exceeded 15 seconds")
            ready, _, _ = select.select([master], [], [], min(remaining, 0.25))
            if not ready:
                continue
            try:
                part = os.read(master, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                break
            if not part:
                break
            output.extend(part)
            if len(output) > 1_000_000:
                raise ValueError("terminal help capture exceeded one MB")
        if child.wait(timeout=2) != 0:
            raise ValueError("terminal help command failed")
    finally:
        if child is not None:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait(timeout=2)
        os.close(master)
        if slave is not None:
            os.close(slave)
        destination.write_bytes(output)
    return {"argv": [str(value) for value in argv], "columns": columns, "rows": rows,
            "bytes": len(output), "sha256": hashlib.sha256(output).hexdigest(), "exit": 0}


def binary(directory, expected_patch, expected_binary=None):
    executable = directory / "rust-anything"
    identity = hashlib.sha256(executable.read_bytes()).hexdigest()
    recorded = (directory / "SHA256SUMS").read_text().split()
    if recorded != [identity, "rust-anything"] or expected_binary not in (None, identity):
        raise ValueError("tool executable differs from the qualified artifact")
    manifest = json.loads((directory / "application-lift-manifest.json").read_bytes())
    if manifest["patchesInOrder"][2]["sha256"] != expected_patch:
        raise ValueError("tool source identity differs from the expected qualification")
    executable.chmod(0o700)
    return executable


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    args = parser.parse_args()
    args.evidence.mkdir(parents=True, exist_ok=False)
    before = binary(args.before.resolve(), "502c766bfd49c41a369af65ea6db2d2562210d03bee7b60bfe40b3900e068746",
                    "9f8f24946aa1119a3a919aa27be349109ce977584344fd5485640ef5bab3b5bc")
    current = json.loads((ROOT / "rust/tooling/application-lift-manifest.json").read_bytes())
    after = binary(args.after.resolve(), current["patchesInOrder"][2]["sha256"])
    captures = []
    for name, executable in (("before", before), ("after", after)):
        for columns in (80, 100):
            destination = args.evidence / f"{name}-{columns}.ansi"
            captures.append(capture([executable, "gate", "--help"], destination, columns, 40))
    (args.evidence / "capture.json").write_text(json.dumps({"captures": captures}, indent=2) + "\n")


if __name__ == "__main__":
    main()
