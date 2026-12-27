"""Offline parser/package contracts and opt-in final linked-release proof."""

from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
from unittest import mock
import warnings
import zipfile

import rust_release as release


VERSION = "1.2.3"


def identity(target: release.Target, version: str = VERSION) -> bytes:
    return release.PREFIX + version.encode("ascii") + b"\0" + target.triple.encode("ascii") + release.SUFFIX


def object_fixture(target: release.Target, programs: tuple[int, ...] = (1,)) -> bytes:
    """Format-parser input only; this is deliberately not a runnable program."""
    if target.goos == "linux":
        data = bytearray(64 + 56 * len(programs))
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<HHI", data, 16, 2, 62 if target.goarch == "amd64" else 183, 1)
        struct.pack_into("<Q", data, 32, 64)
        struct.pack_into("<HHH", data, 52, 64, 56, len(programs))
        for index, kind in enumerate(programs):
            struct.pack_into("<I", data, 64 + index * 56, kind)
    elif target.goos == "windows":
        data = bytearray(64 + 24 + 112)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 60, 64)
        data[64:68] = b"PE\0\0"
        struct.pack_into("<H", data, 68, 0x8664 if target.goarch == "amd64" else 0xAA64)
        struct.pack_into("<HHH", data, 84, 112, 2, 0x20B)
    else:
        data = bytearray(32 + 24)
        data[:4] = b"\xcf\xfa\xed\xfe"
        struct.pack_into("<IIIII", data, 4,
                         0x01000007 if target.goarch == "amd64" else 0x0100000C,
                         0, 2, 1, 24)
        struct.pack_into("<IIIIII", data, 32, 0x32, 24, 1, 0, 0, 0)
    return bytes(data)


def binary_fixture(target: release.Target, version: str = VERSION,
                   programs: tuple[int, ...] = (1,)) -> bytes:
    return object_fixture(target, programs) + identity(target, version)


def version_args(**overrides) -> argparse.Namespace:
    return argparse.Namespace(**({"version": None, "tag": None, "development": False} | overrides))


class VersionContracts(unittest.TestCase):
    def test_default_release_and_development_version_syntax(self):
        self.assertEqual(release.selected_version(version_args()), "0.0.1")
        self.assertEqual(release.selected_version(version_args(tag="v1.2.3")), VERSION)
        for version in ("0.0.1", VERSION, "1.2.3-rc.1+build.001",
                        "999.0.0-dev--0.0.0+abc123", "999.0.0-dev--3.14.15+abcdef01"):
            with self.subTest(version=version):
                self.assertEqual(release.validate_version(version), version)
        for version in ("", "v1.2.3", "01.2.3", "1.02.3", "1.2.03", "1.2", "1.2.3.4",
                        "1.2.3-", "1.2.3-01", "1.2.3-a..b", "1.2.3+", "1.2.3+a+b",
                        "1.2.3\ncargo::rustc-env=BAD=1", "1.2.3+\0tail", "1.2.3+é",
                        "1.2.3+" + "a" * 128):
            with self.subTest(version=version), self.assertRaises(release.ReleaseError):
                release.validate_version(version)
        with self.assertRaisesRegex(release.ReleaseError, "start with v"):
            release.selected_version(version_args(tag=VERSION))

    def test_development_uses_nearest_reachable_tag_and_current_revision(self):
        with tempfile.TemporaryDirectory(prefix="cron-person-version-git-") as scratch:
            directory = Path(scratch)
            env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
            env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                       GIT_AUTHOR_NAME="Release contract", GIT_AUTHOR_EMAIL="test@example.invalid",
                       GIT_COMMITTER_NAME="Release contract", GIT_COMMITTER_EMAIL="test@example.invalid")
            with mock.patch.dict(os.environ, env, clear=True):
                def git(*args):
                    return subprocess.run(["git", "-c", "commit.gpgsign=false", *args], cwd=directory,
                                          check=True, capture_output=True, timeout=10).stdout.decode("ascii").strip()

                git("init", "--quiet")
                git("commit", "--quiet", "--allow-empty", "-m", "first fixture commit")
                revision = git("rev-parse", "--short", "HEAD")
                self.assertEqual(release.selected_version(version_args(development=True), directory),
                                 f"999.0.0-dev--0.0.0+{revision}")
                git("tag", "v99.0.0")
                git("commit", "--quiet", "--allow-empty", "-m", "second fixture commit")
                git("tag", "v1.2.3")
                git("commit", "--quiet", "--allow-empty", "-m", "third fixture commit")
                revision = git("rev-parse", "--short", "HEAD")
                self.assertEqual(release.selected_version(version_args(development=True), directory),
                                 f"999.0.0-dev--1.2.3+{revision}")


class ObjectContracts(unittest.TestCase):
    def test_all_six_object_targets_and_archive_names(self):
        self.assertEqual({target.key for target in release.TARGETS},
                         {f"{goos}/{arch}" for goos in ("linux", "darwin", "windows")
                          for arch in ("amd64", "arm64")})
        self.assertEqual(len(release.expected_archives(VERSION)), 12)
        for target in release.TARGETS:
            with self.subTest(target=target.key):
                data = binary_fixture(target)
                result = release.inspect_binary(data, VERSION, target)
                self.assertEqual(result["sha256"], hashlib.sha256(data).hexdigest())
                self.assertEqual(result["target"], target.triple)
                self.assertEqual(release.object_target(data), (target.goos, target.goarch))
                suffix = ".zip" if target.goos == "windows" else ".tar.gz"
                self.assertEqual(target.archives(VERSION),
                                 (f"cron-person_{VERSION}_{target.goos}_{target.goarch}{suffix}",
                                  f"cron-person_{target.goos}_{target.goarch}{suffix}"))

    def test_architecture_version_and_private_target_are_independently_checked(self):
        for target in release.TARGETS:
            other = release.target_for(f"{target.goos}/{'arm64' if target.goarch == 'amd64' else 'amd64'}")
            with self.subTest(target=target.key):
                with self.assertRaisesRegex(release.ReleaseError, "object target"):
                    release.inspect_binary(object_fixture(other) + identity(target), VERSION, target)
                with self.assertRaisesRegex(release.ReleaseError, "identity"):
                    release.inspect_binary(object_fixture(target) + identity(other), VERSION, target)
                with self.assertRaisesRegex(release.ReleaseError, "identity"):
                    release.inspect_binary(binary_fixture(target), "1.2.4", target)

    def test_marker_absence_duplication_truncation_and_encoding_fail_closed(self):
        target = release.target_for("linux/amd64")
        header = object_fixture(target)
        for bad, message in (
            (header, "exactly one"),
            (binary_fixture(target) + identity(target), "exactly one"),
            (header + release.PREFIX + b"1.2.3\0unterminated", "terminator"),
            (header + release.PREFIX + b"\xff" + release.SUFFIX, "ASCII"),
            (header + release.PREFIX + b"x" * 513 + release.SUFFIX, "oversized"),
        ):
            with self.subTest(message=message), self.assertRaisesRegex(release.ReleaseError, message):
                release.inspect_binary(bad, VERSION, target)
        with mock.patch.object(release, "MAX_BINARY_BYTES", len(header)):
            with self.assertRaisesRegex(release.ReleaseError, "inspection limit"):
                release.inspect_binary(binary_fixture(target), VERSION, target)

    def test_arm64_linux_release_preserves_published_static_link_contract(self):
        target = release.target_for("linux/arm64")
        self.assertEqual(target.triple, "aarch64-unknown-linux-musl")
        self.assertTrue(target.static_elf)
        for programs in ((1, 2), (1, 3), (1, 2, 3)):
            with self.subTest(programs=programs), self.assertRaisesRegex(release.ReleaseError, "PT_INTERP"):
                release.inspect_binary(binary_fixture(target, programs=programs), VERSION, target)
        # The published amd64 executable has both segments; GNU remains supported.
        target = release.target_for("linux/amd64")
        release.inspect_binary(binary_fixture(target, programs=(1, 2, 3)), VERSION, target)

    def test_malformed_headers_and_wrong_platform_do_not_gain_identity_from_marker(self):
        cases = []
        elf = bytearray(object_fixture(release.target_for("linux/amd64")))
        for offset, replacement in ((4, b"\x01"), (7, b"\x09"), (16, b"\x01\0"),
                                    (18, b"\x03\0"), (54, b"\x01\0"), (56, b"\xff\xff")):
            value = elf.copy()
            value[offset:offset + len(replacement)] = replacement
            cases.append(value)
        pe = bytearray(object_fixture(release.target_for("windows/amd64")))
        for offset, replacement in ((64, b"NOPE"), (86, b"\x02\x20"), (88, b"\x0b\x01"),
                                    (60, b"\xff\xff\xff\x7f")):
            value = pe.copy()
            value[offset:offset + len(replacement)] = replacement
            cases.append(value)
        macho = bytearray(object_fixture(release.target_for("darwin/amd64")))
        for offset, replacement in ((12, b"\x01\0\0\0"), (16, b"\x02\0\0\0"),
                                    (36, b"\x04\0\0\0"), (40, b"\x02\0\0\0")):
            value = macho.copy()
            value[offset:offset + len(replacement)] = replacement
            cases.append(value)
        cases.extend((b"", b"#!/bin/sh\n", b"\x7fELF", b"MZ", b"\xcf\xfa\xed\xfe"))
        for index, data in enumerate(cases):
            with self.subTest(index=index), self.assertRaises(release.ReleaseError):
                release.object_target(bytes(data))

    def test_build_plan_uses_explicit_cache_target_and_stripped_lto_profile(self):
        target = release.target_for("linux/arm64")
        plan = release.build_plan(target, VERSION, Path("owned-cache"), Path("owned-output"))
        self.assertEqual(plan["built_binary"], str(Path("owned-cache") / target.triple / "release/cron-person"))
        self.assertEqual(plan["env"]["CRON_PERSON_BUILD_VERSION"], VERSION)
        self.assertEqual(plan["env"]["CARGO_PROFILE_RELEASE_LTO"], "thin")
        self.assertIn("--locked", plan["argv"])
        self.assertIn("--offline", plan["argv"])
        self.assertEqual(plan["argv"][-2:], ["--target-dir", "owned-cache"])


class NativeBuildContracts(unittest.TestCase):
    def test_native_hosts_keep_the_release_matrix_and_static_arm64_release_separate(self):
        expected = {
            ("Linux", "x86_64"): "x86_64-unknown-linux-gnu",
            ("Linux", "aarch64"): "aarch64-unknown-linux-gnu",
            ("Darwin", "x86_64"): "x86_64-apple-darwin",
            ("Darwin", "arm64"): "aarch64-apple-darwin",
            ("Windows", "AMD64"): "x86_64-pc-windows-msvc",
            ("Windows", "ARM64"): "aarch64-pc-windows-msvc",
        }
        for host, triple in expected.items():
            with self.subTest(host=host):
                self.assertEqual(release.native_target(*host).triple, triple)
        self.assertTrue(release.target_for("linux/arm64").static_elf)
        self.assertFalse(release.native_target("Linux", "aarch64").static_elf)
        for host in (("FreeBSD", "x86_64"), ("Linux", "riscv64")):
            with self.subTest(host=host), self.assertRaises(release.ReleaseError):
                release.native_target(*host)

    def test_native_build_sets_empty_root_and_copies_validated_output_without_go_discovery(self):
        target = release.native_target("Linux", "x86_64")
        with tempfile.TemporaryDirectory(prefix="cron-person-native-plan-") as scratch:
            root = Path(scratch)
            output = root / "bin" / target.executable
            cache = root / "cache"
            built = cache / target.triple / "release" / target.executable

            def execute(argv, *, env, timeout):
                self.assertEqual(argv[0], "cargo")
                self.assertNotIn("go", argv)
                self.assertEqual(env["GOROOT"], "")
                self.assertEqual(env["CRON_PERSON_BUILD_VERSION"], VERSION)
                self.assertEqual(env["PATH"], "")
                self.assertEqual(timeout, 1800)
                built.parent.mkdir(parents=True)
                built.write_bytes(binary_fixture(target))

            with mock.patch.dict(os.environ, {"PATH": ""}, clear=True), \
                    mock.patch.object(release, "native_target", return_value=target), \
                    mock.patch.object(release, "run_owned", side_effect=execute) as command:
                result = release.build_native(VERSION, cache, output)
            command.assert_called_once()
            self.assertEqual(output.read_bytes(), built.read_bytes())
            self.assertEqual(result["binary"]["version"], VERSION)
            self.assertEqual(sorted(output.parent.iterdir()), [output])

    def test_explicit_timezone_root_survives_native_build(self):
        with mock.patch.dict(os.environ, {"GOROOT": "/explicit/toolchain"}), \
                mock.patch.object(release, "build", return_value={}) as build:
            release.build_native(VERSION, Path("cache"), Path("output"))
        self.assertEqual(build.call_args.kwargs["environment"]["GOROOT"], "/explicit/toolchain")


class ArchiveContracts(unittest.TestCase):
    def setUp(self):
        self.scratch = self.enterContext(tempfile.TemporaryDirectory(prefix="cron-person-release-assets-"))
        self.root = Path(self.scratch)
        self.assets = self.root / "assets"

    def all_assets(self):
        for target in release.TARGETS:
            binary = self.root / target.goos / target.goarch / target.executable
            binary.parent.mkdir(parents=True)
            binary.write_bytes(binary_fixture(target))
            release.package(binary, VERSION, target, self.assets)

    def test_twelve_archives_checksums_and_existing_source_notices_round_trip(self):
        self.all_assets()
        result = release.write_checksums(self.assets, VERSION)
        self.assertEqual(len(result["archives"]), 12)
        self.assertEqual(len(release.inspect_archives(self.assets, VERSION, True)["archives"]), 12)
        for target in release.TARGETS:
            for name in target.archives(VERSION):
                self.assertEqual(release.archive_binary(self.assets / name, target.executable), binary_fixture(target))
        with tarfile.open(self.assets / release.target_for("linux/amd64").archives(VERSION)[0], "r:gz") as archive:
            for name in ("LICENSE", "README.md", "rust/app/NOTICES.md",
                         "rust/go-timezone-rs/NOTICES.md", "rust/go-timezone-rs/LICENSE",
                         "rust/cronrc-rs/THIRD-PARTY-NOTICES.md", "rust/display-rs/THIRD_PARTY_NOTICES.txt",
                         "cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt"):
                with archive.extractfile(name) as source:
                    self.assertEqual(source.read(), (release.ROOT / name).read_bytes())
        with self.assertRaises(release.ReleaseError):
            release.write_checksums(self.assets, VERSION)

    def test_independent_asset_failures_and_extra_inventory_are_reported_together(self):
        self.all_assets()
        release.write_checksums(self.assets, VERSION)
        names = list(release.expected_archives(VERSION))[:2]
        for name in names:
            (self.assets / name).write_bytes(b"not an archive")
        (self.assets / "unexpected.txt").write_text("extra", encoding="ascii")
        with self.assertRaises(release.ReleaseError) as failure:
            release.inspect_archives(self.assets, VERSION, True)
        for name in [*names, "unexpected.txt"]:
            self.assertIn(name, str(failure.exception))

    def test_duplicate_and_mismatched_checksums_are_rejected(self):
        self.all_assets()
        release.write_checksums(self.assets, VERSION)
        manifest = self.assets / "checksums.txt"
        original = manifest.read_text(encoding="ascii")
        manifest.write_text(original + original.splitlines()[0] + "\n", encoding="ascii")
        with self.assertRaisesRegex(release.ReleaseError, "duplicate checksum"):
            release.inspect_archives(self.assets, VERSION, True)
        manifest.write_text("0" * 64 + original[64:], encoding="ascii")
        with self.assertRaisesRegex(release.ReleaseError, "checksum does not match"):
            release.inspect_archives(self.assets, VERSION, True)

    def test_correct_names_cannot_hide_directories_in_place_of_required_files(self):
        self.all_assets()
        release.write_checksums(self.assets, VERSION)
        archive = self.assets / next(iter(release.expected_archives(VERSION)))
        archive.unlink()
        archive.mkdir()
        manifest = self.assets / "checksums.txt"
        manifest.unlink()
        manifest.mkdir()
        with self.assertRaises(release.ReleaseError) as failure:
            release.inspect_archives(self.assets, VERSION, True)
        self.assertIn(archive.name + ": release archive", str(failure.exception))
        self.assertIn("checksums.txt is missing or not a regular file", str(failure.exception))

    def test_archives_reject_duplicate_or_linked_binary_members(self):
        data = binary_fixture(release.target_for("windows/amd64"))
        path = self.root / "duplicate.zip"
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("cron-person.exe", data)
                archive.writestr("cron-person.exe", data)
        with self.assertRaises(release.ReleaseError):
            release.archive_binary(path, "cron-person.exe")
        path = self.root / "linked.zip"
        entry = zipfile.ZipInfo("cron-person.exe")
        entry.create_system = 3
        entry.external_attr = 0o120777 << 16
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr(entry, data)
        with self.assertRaises(release.ReleaseError):
            release.archive_binary(path, "cron-person.exe")
        path = self.root / "linked.tar.gz"
        with tarfile.open(path, "w:gz") as archive:
            entry = tarfile.TarInfo("cron-person")
            entry.type = tarfile.SYMTYPE
            entry.linkname = "elsewhere"
            archive.addfile(entry)
        with self.assertRaises(release.ReleaseError):
            release.archive_binary(path, "cron-person")

    def test_existing_archive_is_preserved_and_partial_owned_archives_are_removed(self):
        target = release.target_for("windows/amd64")
        binary = self.root / target.executable
        binary.write_bytes(binary_fixture(target))
        self.assets.mkdir()
        existing = self.assets / target.archives(VERSION)[1]
        existing.write_bytes(b"owned by another invocation")
        with self.assertRaisesRegex(release.ReleaseError, "refusing to replace"):
            release.package(binary, VERSION, target, self.assets)
        self.assertEqual(existing.read_bytes(), b"owned by another invocation")
        self.assertFalse((self.assets / target.archives(VERSION)[0]).exists())
        existing.unlink()
        with mock.patch.object(zipfile.ZipFile, "write", side_effect=OSError("injected archive write failure")):
            with self.assertRaisesRegex(OSError, "injected archive write failure"):
                release.package(binary, VERSION, target, self.assets)
        self.assertEqual(list(self.assets.iterdir()), [])


class OwnedCommandContracts(unittest.TestCase):
    def test_signal_does_not_interrupt_pipe_collection(self):
        process = mock.Mock(returncode=0)
        output = [b"", b""]

        def communicate(timeout):
            if not output[0]:
                signal.getsignal(signal.SIGTERM)(signal.SIGTERM, None)
                output[:] = [b"partial\xff\n", b"diagnostic\xfe\n"]
                raise subprocess.TimeoutExpired("fixture", timeout, *output)
            return tuple(output)

        process.communicate.side_effect = communicate
        with mock.patch.object(release.subprocess, "Popen", return_value=process), \
                mock.patch.object(release, "stop_owned") as cleanup:
            with self.assertRaises(release.CommandCancelled) as failure:
                release.run_owned(["fixture"], env={}, timeout=30, capture=True)
        cleanup.assert_called_once_with(process)
        self.assertEqual(failure.exception.stdout, b"partial\xff\n")
        self.assertEqual(failure.exception.stderr, b"diagnostic\xfe\n")

    @unittest.skipUnless(sys.platform.startswith("linux"),
                         "Linux subreaper proves redirected descendant cleanup")
    def test_sigterm_to_helper_kills_and_reaps_redirected_term_ignoring_descendants(self):
        self.check_redirected_descendant_cleanup("cancel")

    @unittest.skipUnless(sys.platform.startswith("linux"),
                         "Linux subreaper proves redirected descendant cleanup")
    def test_successful_transport_kills_and_reaps_redirected_term_ignoring_descendants(self):
        self.check_redirected_descendant_cleanup("success")

    def check_redirected_descendant_cleanup(self, mode):
        uv = shutil.which("uv")
        self.assertIsNotNone(uv, "Python subprocess contracts use the existing uv installation")
        libc = ctypes.CDLL(None, use_errno=True)
        previous = ctypes.c_int()
        self.assertEqual(libc.prctl(37, ctypes.byref(previous), 0, 0, 0), 0, "PR_GET_CHILD_SUBREAPER")
        self.assertEqual(libc.prctl(36, 1, 0, 0, 0), 0, "PR_SET_CHILD_SUBREAPER")
        process = None
        manifest = None
        descendants = set()
        def children(pid):
            try:
                return {int(value) for value in Path(f"/proc/{pid}/task/{pid}/children").read_text().split()}
            except FileNotFoundError:
                return set()

        baseline = children(os.getpid())

        def reap(pid):
            previous_mask = signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGCHLD})
            try:
                deadline = time.monotonic() + 5
                while True:
                    try:
                        actual, _ = os.waitpid(pid, os.WNOHANG)
                    except ChildProcessError:
                        # Either its parent reaped it, or that killed parent has not
                        # exited yet and the kernel has not handed it to us.
                        try:
                            os.kill(pid, 0)
                        except ProcessLookupError:
                            return
                    else:
                        if actual == pid:
                            return
                    remaining = deadline - time.monotonic()
                    self.assertGreater(remaining, 0, f"owned descendant {pid} did not exit")
                    signal.sigtimedwait({signal.SIGCHLD}, min(remaining, 0.05))
            finally:
                signal.pthread_sigmask(signal.SIG_SETMASK, previous_mask)
        try:
            with tempfile.TemporaryDirectory(prefix="cp-release-cancel-") as scratch:
                root = Path(scratch)
                address = str(root / "ready.sock")
                child = root / "child.py"
                worker = root / "worker.py"
                driver = root / "driver.py"
                child.write_text(
                    "import json, os, signal, socket, sys\n"
                    "signal.signal(signal.SIGTERM, signal.SIG_IGN)\n"
                    "with socket.socket(socket.AF_UNIX) as channel:\n"
                    "    channel.connect(sys.argv[1])\n"
                    "    channel.sendall(json.dumps({'pid': os.getpid()}).encode())\n"
                    "while True: signal.pause()\n", encoding="ascii")
                worker.write_text(
                    "import json, os, socket, subprocess, sys\n"
                    "with socket.socket(socket.AF_UNIX) as ready:\n"
                    "    ready.bind(sys.argv[1] + '.child')\n"
                    "    ready.listen(1)\n"
                    "    child = subprocess.Popen([sys.argv[2], 'run', '--no-project', 'python', '-B', sys.argv[3], sys.argv[1] + '.child'], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)\n"
                    "    channel, _ = ready.accept()\n"
                    "    with channel: pid = json.loads(channel.recv(1024))['pid']\n"
                    "os.write(1, b'partial\\xff\\n')\n"
                    "os.write(2, b'diagnostic\\xfe\\n')\n"
                    "with socket.socket(socket.AF_UNIX) as channel:\n"
                    "    channel.connect(sys.argv[1])\n"
                    "    channel.sendall(json.dumps({'helper': int(os.environ['RELEASE_TEST_HELPER_PID']), 'group': os.getpgrp(), 'descendants': list({child.pid, pid})}).encode())\n"
                    "    channel.recv(1)\n", encoding="ascii")
                driver.write_text(
                    "import os, sys\n"
                    "from pathlib import Path\n"
                    f"sys.path.insert(0, {str(release.ROOT / 'scripts')!r})\n"
                    "import rust_release\n"
                    "original_stop = rust_release.stop_owned\n"
                    "def cleanup_then_fail(process):\n"
                    "    original_stop(process)\n"
                    "    raise PermissionError('injected cleanup permission failure')\n"
                    "if sys.argv[5] == 'cancel': rust_release.stop_owned = cleanup_then_fail\n"
                    "try:\n"
                    "    result = rust_release.run_owned([sys.argv[1], 'run', '--no-project', 'python', '-B', sys.argv[2], sys.argv[3], sys.argv[1], sys.argv[4]], env=dict(os.environ, RELEASE_TEST_HELPER_PID=str(os.getpid())), timeout=30, capture=True, cleanup_success=sys.argv[5] == 'success')\n"
                    "    os.write(1, result.stdout)\n"
                    "    os.write(2, result.stderr)\n"
                    "except rust_release.CommandCancelled as error:\n"
                    "    Path(sys.argv[3] + '.stdout').write_bytes(error.stdout)\n"
                    "    Path(sys.argv[3] + '.stderr').write_bytes(error.stderr)\n"
                    "    print(rust_release.failure_message(error), file=sys.stderr)\n"
                    "    raise SystemExit(128 + error.number)\n", encoding="ascii")
                with socket.socket(socket.AF_UNIX) as server:
                    server.settimeout(10)
                    server.bind(address)
                    server.listen(1)
                    process = subprocess.Popen([uv, "run", "--no-project", "python", "-B", str(driver),
                                                uv, str(worker), address, str(child), mode],
                                               start_new_session=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    try:
                        channel, _ = server.accept()
                        with channel:
                            channel.settimeout(10)
                            manifest = json.loads(channel.recv(4096))
                            descendants.update(manifest["descendants"])
                            if mode == "cancel":
                                os.kill(manifest["helper"], signal.SIGTERM)
                            else:
                                channel.sendall(b"X")
                            stdout, stderr = process.communicate(timeout=10)
                            self.assertEqual(process.returncode, 128 + signal.SIGTERM if mode == "cancel" else 0,
                                             (stdout, stderr, manifest))
                            if mode == "cancel":
                                self.assertEqual(Path(address + '.stdout').read_bytes(), b"partial\xff\n")
                                self.assertEqual(Path(address + '.stderr').read_bytes(), b"diagnostic\xfe\n")
                                self.assertIn(b"owned command cancelled by signal 15", stderr)
                                self.assertIn(b"owned command cleanup failed: PermissionError: injected cleanup permission failure", stderr)
                            else:
                                self.assertEqual(stdout, b"partial\xff\n")
                                self.assertEqual(stderr, b"diagnostic\xfe\n")
                            for pid in descendants:
                                reap(pid)
                                with self.assertRaises(ProcessLookupError):
                                    os.kill(pid, 0)
                    finally:
                        # Kill/reap every known owned group before fixture removal,
                        # including when a failed assertion interrupts the proof.
                        owned = children(os.getpid()) - baseline
                        pending = list(owned)
                        while pending:
                            for descendant in children(pending.pop()) - owned:
                                owned.add(descendant)
                                pending.append(descendant)
                        groups = {process.pid}
                        if manifest:
                            groups.add(manifest["group"])
                        for pid in owned:
                            try:
                                group = os.getpgid(pid)
                                if group != os.getpgrp():
                                    groups.add(group)
                            except ProcessLookupError:
                                pass
                        for group in groups:
                            try:
                                os.killpg(group, signal.SIGKILL)
                            except ProcessLookupError:
                                pass
                        process.communicate(timeout=10)
                        # Subreaper adoption also covers a readiness timeout
                        # before the worker could report descendant identities.
                        descendants.update(children(os.getpid()) - baseline)
                        for pid in descendants:
                            reap(pid)
        finally:
            self.assertEqual(libc.prctl(36, previous.value, 0, 0, 0), 0, "restore subreaper state")


class LinkedReleaseProof(unittest.TestCase):
    def test_actual_stripped_lto_binary_identity_startup_archives_and_negative_checks(self):
        names = ("CRON_PERSON_RUST_RELEASE_BINARY", "CRON_PERSON_RUST_RELEASE_VERSION", "CRON_PERSON_RUST_RELEASE_TARGET")
        if not all(os.environ.get(name) for name in names):
            if os.environ.get("CRON_PERSON_REQUIRE_LINKED_RELEASE") == "1":
                self.fail("hosted linked-release proof requires all three CRON_PERSON_RUST_RELEASE_* inputs")
            self.skipTest("no actual linked release supplied; format fixtures do not establish native acceptance")
        path = Path(os.environ[names[0]])
        version = os.environ[names[1]]
        target = release.target_for(os.environ[names[2]])
        result = release.verify_binary(path, version, target, run=True)
        self.assertTrue(result["native_version_executed"])
        data = release.read_binary(path)
        wrong = release.target_for(f"{target.goos}/{'arm64' if target.goarch == 'amd64' else 'amd64'}")
        with self.assertRaisesRegex(release.ReleaseError, "object target"):
            release.inspect_binary(data, version, wrong)
        with self.assertRaisesRegex(release.ReleaseError, "identity"):
            different_version = "0.0.0-invalid-proof" if version != "0.0.0-invalid-proof" else "0.0.1-invalid-proof"
            release.inspect_binary(data, different_version, target)
        with self.assertRaisesRegex(release.ReleaseError, "exactly one"):
            release.inspect_binary(data + identity(target, version), version, target)
        with tempfile.TemporaryDirectory(prefix="cron-person-linked-release-") as scratch:
            directory = Path(scratch)
            names = release.package(path, version, target, directory)
            self.assertEqual(len(names), 2)
            for name in names:
                metadata = release.inspect_binary(release.archive_binary(directory / name, target.executable), version, target)
                self.assertEqual(metadata["sha256"], result["sha256"])


if __name__ == "__main__":
    unittest.main()
