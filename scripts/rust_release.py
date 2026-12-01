#!/usr/bin/env python3
"""Native Rust build, packaging and local artifact verification."""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_VERSION = "0.0.1"
PREFIX = b"\0cron-person-native-build-v1\0"
SUFFIX = b"\0end-cron-person-native-build\0"
MAX_BINARY_BYTES = 256 * 1024 * 1024
VERSION_PATTERN = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?",
    re.ASCII,
)


class ReleaseError(ValueError):
    """A candidate artifact or requested build does not satisfy its contract."""


class CommandCancelled(BaseException):
    def __init__(self, number: int):
        super().__init__(f"owned command cancelled by signal {number}")
        self.number = number


def failure_message(error: BaseException) -> str:
    return "\n".join((str(error), *getattr(error, "__notes__", ())))


@dataclass(frozen=True)
class Target:
    goos: str
    goarch: str
    triple: str
    static_elf: bool = False

    @property
    def key(self) -> str:
        return f"{self.goos}/{self.goarch}"

    @property
    def executable(self) -> str:
        return "cron-person.exe" if self.goos == "windows" else "cron-person"

    def archives(self, version: str) -> tuple[str, str]:
        extension = ".zip" if self.goos == "windows" else ".tar.gz"
        return (
            f"cron-person_{version}_{self.goos}_{self.goarch}{extension}",
            f"cron-person_{self.goos}_{self.goarch}{extension}",
        )


# The published v1.0.0 ARM64 Linux executable is static; amd64 is dynamic.
# Native application qualification's GNU ARM64 target is not the release target.
TARGETS = tuple(
    Target(*values)
    for values in (
        ("linux", "amd64", "x86_64-unknown-linux-gnu"),
        ("linux", "arm64", "aarch64-unknown-linux-musl", True),
        ("darwin", "amd64", "x86_64-apple-darwin"),
        ("darwin", "arm64", "aarch64-apple-darwin"),
        ("windows", "amd64", "x86_64-pc-windows-msvc"),
        ("windows", "arm64", "aarch64-pc-windows-msvc"),
    )
)


def validate_version(version: str) -> str:
    match = VERSION_PATTERN.fullmatch(version)
    if not match or len(version) > 128:
        raise ReleaseError("version must be an ASCII semantic version of at most 128 bytes")
    prerelease = match.group(4)
    if prerelease and any(
        part.isdigit() and len(part) > 1 and part.startswith("0")
        for part in prerelease.split(".")
    ):
        raise ReleaseError("numeric prerelease identifiers must not have leading zeroes")
    return version


def target_for(key: str) -> Target:
    for target in TARGETS:
        if key == target.key:
            return target
    raise ReleaseError(f"unsupported release target {key!r}")


def native_target(system: str | None = None, machine: str | None = None) -> Target:
    """Development follows the native host; ARM64 musl remains a release policy."""
    goos = {"Linux": "linux", "Darwin": "darwin", "Windows": "windows"}.get(
        platform.system() if system is None else system)
    goarch = {"x86_64": "amd64", "amd64": "amd64", "arm64": "arm64", "aarch64": "arm64"}.get(
        (platform.machine() if machine is None else machine).lower())
    target = target_for(f"{goos}/{goarch}")
    if target.key == "linux/arm64":
        return Target("linux", "arm64", "aarch64-unknown-linux-gnu")
    return target


def git_output(*args: str, directory: Path = ROOT) -> str:
    result = subprocess.run(
        ["git", *args], cwd=directory, check=True, capture_output=True, timeout=10
    )
    return result.stdout.decode("ascii").strip()


def selected_version(args: argparse.Namespace, directory: Path = ROOT) -> str:
    if args.tag is not None:
        if not args.tag.startswith("v"):
            raise ReleaseError("release tag must start with v")
        return validate_version(args.tag[1:])
    if args.development:
        try:
            tag = git_output("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", directory=directory)
        except subprocess.CalledProcessError:
            tag = "v0.0.0"
        base = validate_version(tag.removeprefix("v"))
        revision = git_output("rev-parse", "--short", "HEAD", directory=directory)
        if not re.fullmatch(r"[0-9a-f]+", revision):
            raise ReleaseError("git revision is not a short hexadecimal object ID")
        return validate_version(f"999.0.0-dev--{base}+{revision}")
    return validate_version(args.version if args.version is not None else DEFAULT_VERSION)


def _header(data: bytes, size: int, label: str) -> None:
    if len(data) < size:
        raise ReleaseError(f"truncated {label} executable header")


def elf_program_types(data: bytes) -> set[int]:
    offset = struct.unpack_from("<Q", data, 32)[0]
    entry_size, count = struct.unpack_from("<HH", data, 54)
    if entry_size != 56 or not count or not offset:
        raise ReleaseError("missing or unsupported ELF64 program-header table")
    _header(data, offset + entry_size * count, "ELF program table")
    return {struct.unpack_from("<I", data, offset + index * entry_size)[0]
            for index in range(count)}


def object_target(data: bytes) -> tuple[str, str]:
    """Inspect only the six supported executable formats, without loading code."""
    if data.startswith(b"\x7fELF"):
        _header(data, 64, "ELF")
        if data[4:7] != b"\x02\x01\x01" or data[7] not in (0, 3):
            raise ReleaseError("expected a 64-bit little-endian Linux ELF executable")
        kind, machine, version = struct.unpack_from("<HHI", data, 16)
        if kind not in (2, 3) or version != 1 or struct.unpack_from("<H", data, 52)[0] != 64:
            raise ReleaseError("invalid ELF executable header")
        elf_program_types(data)
        arch = {62: "amd64", 183: "arm64"}.get(machine)
        if arch:
            return "linux", arch
    elif data.startswith(b"MZ"):
        _header(data, 64, "DOS/PE")
        offset = struct.unpack_from("<I", data, 60)[0]
        _header(data, offset + 26, "PE")
        if data[offset:offset + 4] != b"PE\0\0":
            raise ReleaseError("missing PE executable signature")
        machine = struct.unpack_from("<H", data, offset + 4)[0]
        optional_size, flags = struct.unpack_from("<HH", data, offset + 20)
        _header(data, offset + 24 + optional_size, "PE optional")
        if optional_size < 112 or struct.unpack_from("<H", data, offset + 24)[0] != 0x20B:
            raise ReleaseError("expected a PE32+ executable")
        if not flags & 2 or flags & 0x2000:
            raise ReleaseError("PE file is not an executable application")
        arch = {0x8664: "amd64", 0xAA64: "arm64"}.get(machine)
        if arch:
            return "windows", arch
    elif data.startswith(b"\xcf\xfa\xed\xfe"):
        _header(data, 32, "Mach-O")
        cpu, _, kind, commands, command_bytes = struct.unpack_from("<IIIII", data, 4)
        if kind != 2:
            raise ReleaseError("Mach-O file is not an executable application")
        _header(data, 32 + command_bytes, "Mach-O load commands")
        offset = 32
        macos = False
        for _ in range(commands):
            if offset + 8 > 32 + command_bytes:
                raise ReleaseError("truncated Mach-O load command")
            command, size = struct.unpack_from("<II", data, offset)
            if size < 8 or offset + size > 32 + command_bytes:
                raise ReleaseError("invalid Mach-O load command size")
            if command == 0x32:  # LC_BUILD_VERSION: platform 1 is macOS.
                if size < 24 or struct.unpack_from("<I", data, offset + 8)[0] != 1:
                    raise ReleaseError("Mach-O build platform is not macOS")
                macos = True
            elif command == 0x24:  # LC_VERSION_MIN_MACOSX.
                if size < 16:
                    raise ReleaseError("truncated macOS minimum-version command")
                macos = True
            elif command in (0x25, 0x2F, 0x30):
                raise ReleaseError("Mach-O minimum-version platform is not macOS")
            offset += size
        if offset != 32 + command_bytes or not macos:
            raise ReleaseError("missing or inconsistent macOS executable platform")
        arch = {0x01000007: "amd64", 0x0100000C: "arm64"}.get(cpu)
        if arch:
            return "darwin", arch
    raise ReleaseError("unsupported native executable format or architecture")


def inspect_binary(data: bytes, version: str, target: Target) -> dict:
    validate_version(version)
    if len(data) > MAX_BINARY_BYTES:
        raise ReleaseError("native executable exceeds the 256 MiB inspection limit")
    actual = object_target(data)
    if actual != (target.goos, target.goarch):
        raise ReleaseError(f"object target {actual[0]}/{actual[1]} does not match {target.key}")
    if target.static_elf and elf_program_types(data) & {2, 3}:  # PT_DYNAMIC / PT_INTERP.
        raise ReleaseError("Linux ARM64 release must have no PT_INTERP or PT_DYNAMIC segments")
    if data.count(PREFIX) != 1:
        raise ReleaseError("expected exactly one native build identity marker")
    start = data.index(PREFIX) + len(PREFIX)
    end = data.find(SUFFIX, start)
    if end < 0 or end - start > 512:
        raise ReleaseError("missing or oversized native build identity terminator")
    try:
        fields = data[start:end].decode("ascii").split("\0")
    except UnicodeDecodeError as error:
        raise ReleaseError("native build identity is not ASCII") from error
    if fields != [version, target.triple]:
        raise ReleaseError(f"native build identity {fields!r} does not match version/target")
    return {"version": version, "target": target.triple, "goos": target.goos,
            "goarch": target.goarch, "static_elf_required": target.static_elf,
            "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def read_binary(path: Path) -> bytes:
    with path.open("rb") as stream:
        data = stream.read(MAX_BINARY_BYTES + 1)
    if len(data) > MAX_BINARY_BYTES:
        raise ReleaseError(f"{path}: executable exceeds the inspection limit")
    return data


def stop_owned(process: subprocess.Popen) -> None:
    if os.name == "nt":
        try:
            killed = subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                    check=False, capture_output=True, timeout=20)
            if killed.returncode and process.poll() is None:
                raise ReleaseError("taskkill could not stop the owned command tree")
        finally:
            if process.poll() is None:
                process.kill()
            process.communicate(timeout=20)
        return
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        process.communicate(timeout=1)
    except subprocess.TimeoutExpired:
        pass
    # A leader can exit while a redirected descendant ignores TERM. Always
    # finish group escalation; waiting for the leader alone is insufficient.
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    process.communicate(timeout=20)


def run_owned(argv: list[str], *, env: dict[str, str], timeout: int,
              capture: bool = False, cleanup_success: bool = False) -> subprocess.CompletedProcess:
    """Bound an owned command, including catchable helper cancellation."""
    process = None
    requested = None
    previous = {}

    def cancel(number, _frame):
        nonlocal requested
        requested = number

    try:
        for number in (signal.SIGTERM, signal.SIGINT):
            previous[number] = signal.signal(number, cancel)
        options = {"start_new_session": True} if os.name != "nt" else {
            "creationflags": subprocess.CREATE_NEW_PROCESS_GROUP,
        }
        process = subprocess.Popen(argv, cwd=ROOT, env=env, stdout=subprocess.PIPE if capture else None,
                                   stderr=subprocess.PIPE if capture else None, **options)
        if requested is not None:
            raise CommandCancelled(requested)
        deadline = time.monotonic() + timeout
        while True:
            if requested is not None:
                raise CommandCancelled(requested)
            try:
                # Raising in a signal handler can interrupt communicate between
                # reading a pipe and saving its bytes. Poll between complete
                # collection attempts so cancellation preserves partial output.
                stdout, stderr = process.communicate(timeout=min(0.1, max(0, deadline - time.monotonic())))
                break
            except subprocess.TimeoutExpired as partial:
                if time.monotonic() >= deadline:
                    raise subprocess.TimeoutExpired(argv, timeout, partial.stdout, partial.stderr) from partial
        if requested is not None:
            raise CommandCancelled(requested)
        result = subprocess.CompletedProcess(argv, process.returncode, stdout, stderr)
        result.check_returncode()
        if cleanup_success:
            stop_owned(process)
            if requested is not None:
                raise CommandCancelled(requested)
        return result
    except BaseException as error:
        if process is not None:
            try:
                stop_owned(process)
            except BaseException as cleanup_error:
                error.add_note(
                    f"owned command cleanup failed: {type(cleanup_error).__name__}: {cleanup_error}")
            if capture:
                snapshot = None
                try:
                    snapshot = process.communicate(timeout=0)
                except subprocess.TimeoutExpired as partial:
                    snapshot = partial.stdout, partial.stderr
                except (OSError, ValueError) as output_error:
                    error.add_note(f"owned command output retention failed: {output_error}")
                if snapshot is not None:
                    if snapshot[0] is not None:
                        error.stdout = snapshot[0]
                    if snapshot[1] is not None:
                        error.stderr = snapshot[1]
        raise
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


def verify_binary(path: Path, version: str, target: Target, run: bool = False) -> dict:
    result = inspect_binary(read_binary(path), version, target)
    if run:
        host_os = {"Linux": "linux", "Darwin": "darwin", "Windows": "windows"}.get(platform.system())
        host_arch = {"x86_64": "amd64", "amd64": "amd64", "arm64": "arm64",
                     "aarch64": "arm64"}.get(platform.machine().lower())
        if (host_os, host_arch) != (target.goos, target.goarch):
            raise ReleaseError("--run requires a native matching OS/architecture host")
        with tempfile.TemporaryDirectory(prefix="cron-person-version-") as scratch:
            receipt = Path(scratch) / "fallback.log"
            env = dict(os.environ, CRON_PERSON_GO_REFERENCE=str(Path(scratch) / "missing-go"),
                       RUST_ANYTHING_FALLBACK_LOG=str(receipt))
            env.pop("RUST_ANYTHING_UNIT_HELP", None)
            output = run_owned([str(path.resolve()), "--version"], env=env, timeout=10, capture=True)
            if output.stdout != f"{version}\n".encode() or output.stderr:
                raise ReleaseError("native --version output does not match the build identity")
            if receipt.exists() and receipt.read_bytes():
                raise ReleaseError("native version request reached Go")
        result["native_version_executed"] = True
    return result


def build_plan(target: Target, version: str, target_dir: Path, output: Path) -> dict:
    validate_version(version)
    return {"target": target.key, "triple": target.triple, "version": version,
            "argv": ["cargo", "build", "--manifest-path", str(ROOT / "rust/app/Cargo.toml"),
                     "--locked", "--offline", "--release", "--target", target.triple,
                     "--target-dir", str(target_dir)],
            "env": {"CRON_PERSON_BUILD_VERSION": version, "CARGO_PROFILE_RELEASE_STRIP": "symbols",
                    "CARGO_PROFILE_RELEASE_LTO": "thin", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "1"},
            "built_binary": str(target_dir / target.triple / "release" / target.executable),
            "output": str(output), "archives": list(target.archives(version))}


def build(target: Target, version: str, target_dir: Path, output: Path,
          *, environment: dict[str, str] | None = None) -> dict:
    plan = build_plan(target, version, target_dir.resolve(), output.resolve())
    run_owned(plan["argv"], env=dict(os.environ if environment is None else environment,
                                  **plan["env"]), timeout=1800)
    source = Path(plan["built_binary"])
    result = verify_binary(source, version, target)
    output.parent.mkdir(parents=True, exist_ok=True)
    if source.resolve() != output.resolve():
        descriptor, temporary = tempfile.mkstemp(prefix=f".{output.name}-", dir=output.parent)
        os.close(descriptor)
        try:
            shutil.copy2(source, temporary)
            os.replace(temporary, output)
        finally:
            Path(temporary).unlink(missing_ok=True)
    return {"plan": plan, "binary": result, "output": str(output)}


def build_native(version: str, target_dir: Path, output: Path | None = None) -> dict:
    target = native_target()
    environment = dict(os.environ)
    # An explicit empty linked fallback is supported by the timezone build script.
    # Ordinary builds never discover or execute Go. Comparative checks capture
    # their own pinned Go source identity before calling the release builder.
    environment.setdefault("GOROOT", "")
    return build(target, version, target_dir, output or ROOT / "bin" / target.executable,
                 environment=environment)


def package(binary: Path, version: str, target: Target, directory: Path) -> list[str]:
    verify_binary(binary, version, target)
    directory.mkdir(parents=True, exist_ok=True)
    files = [(binary, target.executable)]
    files.extend((ROOT / name, name) for name in ("README.md", "LICENSE") if (ROOT / name).is_file())
    # Source-port notices have several established names. Include each file,
    # plus the embedded frontend's notice, rather than losing those at packaging.
    notices = set()
    for pattern in ("*/NOTICES.md", "*/THIRD_PARTY_NOTICES.txt", "*/THIRD-PARTY-NOTICES.md", "*/LICENSE-GO"):
        notices.update((ROOT / "rust").glob(pattern))
    notices.add(ROOT / "cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt")
    notices.add(ROOT / "rust/go-timezone-rs/LICENSE")
    files.extend((path, path.relative_to(ROOT).as_posix()) for path in sorted(notices) if path.is_file())
    archives = target.archives(version)
    for name in archives:
        destination = directory / name
        if destination.exists():
            raise ReleaseError(f"refusing to replace existing archive {destination}")
    created = []
    try:
        for name in archives:
            destination = directory / name
            with destination.open("xb") as stream:
                created.append(destination)
                if name.endswith(".zip"):
                    with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as archive:
                        for source, member in files:
                            archive.write(source, member)
                else:
                    with tarfile.open(fileobj=stream, mode="w:gz") as archive:
                        for source, member in files:
                            archive.add(source, arcname=member, recursive=False)
    except BaseException:
        # Only destinations newly created by this invocation can be removed.
        for destination in created:
            destination.unlink(missing_ok=True)
        raise
    return list(archives)


def archive_binary(path: Path, executable: str) -> bytes:
    if path.name.endswith(".zip"):
        with zipfile.ZipFile(path) as archive:
            matches = [entry for entry in archive.infolist() if entry.filename == executable]
            if len(matches) != 1:
                raise ReleaseError("archive must contain one bounded native executable")
            entry = matches[0]
            file_type = stat.S_IFMT(entry.external_attr >> 16)
            if (entry.is_dir() or entry.file_size > MAX_BINARY_BYTES
                    or (entry.create_system == 3 and file_type not in (0, stat.S_IFREG))):
                raise ReleaseError("archive must contain one bounded native executable")
            with archive.open(entry) as stream:
                return stream.read(MAX_BINARY_BYTES + 1)
    with tarfile.open(path, "r:gz") as archive:
        matches = [entry for entry in archive.getmembers() if entry.name == executable]
        if len(matches) != 1 or not matches[0].isfile() or matches[0].size > MAX_BINARY_BYTES:
            raise ReleaseError("archive must contain one bounded native executable")
        stream = archive.extractfile(matches[0])
        if stream is None:
            raise ReleaseError("archive executable cannot be opened")
        with stream:
            return stream.read(MAX_BINARY_BYTES + 1)


def expected_archives(version: str) -> dict[str, Target]:
    validate_version(version)
    return {name: target for target in TARGETS for name in target.archives(version)}


def inspect_archives(directory: Path, version: str, with_checksums: bool) -> dict:
    expected = expected_archives(version)
    names = {entry.name for entry in directory.iterdir()}
    allowed = set(expected) | ({"checksums.txt"} if with_checksums else set())
    failures = []
    if names != allowed:
        failures.append(f"asset inventory mismatch: missing={sorted(allowed - names)!r}, extra={sorted(names - allowed)!r}")
    binaries = {}
    sums = {}
    for name, target in expected.items():
        path = directory / name
        if not path.is_file():
            failures.append(f"{name}: release archive is missing or not a regular file")
            continue
        try:
            binaries[name] = inspect_binary(archive_binary(path, target.executable), version, target)
            with path.open("rb") as stream:
                sums[name] = hashlib.file_digest(stream, "sha256").hexdigest()
        except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as error:
            failures.append(f"{name}: {error}")
    manifest = directory / "checksums.txt"
    if with_checksums and not manifest.is_file():
        failures.append("checksums.txt is missing or not a regular file")
    elif with_checksums:
        recorded = {}
        try:
            lines = manifest.read_text(encoding="ascii").splitlines()
        except (OSError, UnicodeError) as error:
            failures.append(f"checksums.txt: {error}")
            lines = []
        for line in lines:
            match = re.fullmatch(r"([0-9a-f]{64})  ([^/\\]+)", line)
            if not match or match[2] in recorded:
                failures.append(f"invalid or duplicate checksum line {line!r}")
                continue
            recorded[match[2]] = match[1]
        if set(recorded) != set(expected):
            failures.append("checksums.txt must name exactly the twelve release archives")
        for name, digest in recorded.items():
            if name in sums and sums[name] != digest:
                failures.append(f"{name}: checksum does not match archive bytes")
    if failures:
        raise ReleaseError("\n".join(failures))
    return {"version": version, "targets": len(TARGETS), "archives": binaries, "checksums": sums}


def write_checksums(directory: Path, version: str) -> dict:
    result = inspect_archives(directory, version, with_checksums=False)
    with (directory / "checksums.txt").open("x", encoding="ascii", newline="\n") as stream:
        stream.writelines(f"{digest}  {name}\n" for name, digest in sorted(result["checksums"].items()))
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("plan", "build", "build-native"):
        child = commands.add_parser(name)
        versions = child.add_mutually_exclusive_group()
        versions.add_argument("--version")
        versions.add_argument("--tag")
        versions.add_argument("--development", action="store_true")
        if name == "build":
            child.add_argument("--target", choices=[target.key for target in TARGETS], required=True)
            child.add_argument("--target-dir", type=Path, required=True)
            child.add_argument("--output", type=Path, required=True)
        elif name == "build-native":
            child.add_argument("--target-dir", type=Path, default=Path(
                os.environ.get("CARGO_TARGET_DIR", ROOT / ".cache/rust-development")))
            child.add_argument("--output", type=Path)
    for name in ("verify-binary", "package"):
        child = commands.add_parser(name)
        child.add_argument("--target", choices=[target.key for target in TARGETS], required=True)
        child.add_argument("--version", required=True)
        child.add_argument("--binary", type=Path, required=True)
        if name == "package":
            child.add_argument("--directory", type=Path, required=True)
        else:
            child.add_argument("--run", action="store_true")
    for name in ("checksums", "verify-assets"):
        child = commands.add_parser(name)
        child.add_argument("--version", required=True)
        child.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "plan":
            version = selected_version(args)
            result = [build_plan(target, version, Path("<target-dir>"), Path("<output>") / target.executable)
                      for target in TARGETS]
        elif args.command == "build":
            result = build(target_for(args.target), selected_version(args), args.target_dir, args.output)
        elif args.command == "build-native":
            result = build_native(selected_version(args), args.target_dir, args.output)
        elif args.command == "verify-binary":
            result = verify_binary(args.binary, args.version, target_for(args.target), args.run)
        elif args.command == "package":
            result = package(args.binary, args.version, target_for(args.target), args.directory)
        elif args.command == "checksums":
            result = write_checksums(args.directory, args.version)
        else:
            result = inspect_archives(args.directory, args.version, with_checksums=True)
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError, zipfile.BadZipFile) as error:
        print(f"FAIL: {failure_message(error)}", file=sys.stderr)
        return 1
    except CommandCancelled as error:
        print(f"FAIL: {failure_message(error)}", file=sys.stderr)
        return 128 + error.number
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
