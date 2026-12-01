"""Bounded native candidate-release checks; this controller never publishes assets.

Run through uv run --no-project python. Setup fetches locked dependencies first;
all Cargo commands here are offline. An aggregate host only inspects foreign bytes.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
import platform
import sys
import tarfile
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import rust_release as RELEASE

HISTORY_SPEC = importlib.util.spec_from_file_location("history_build", ROOT / "rust/reference/history-build.py")
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)

TOOLCHAIN = "1.100.0"
PROFILE = {"strip": "symbols", "lto": "thin", "codegen_units": 1}
HOSTS = {
    "linux/amd64": ("x86_64-unknown-linux-gnu", "X64"),
    "linux/arm64": ("aarch64-unknown-linux-gnu", "ARM64"),
    "darwin/amd64": ("x86_64-apple-darwin", "X64"),
    "darwin/arm64": ("aarch64-apple-darwin", "ARM64"),
    "windows/amd64": ("x86_64-pc-windows-msvc", "X64"),
    "windows/arm64": ("aarch64-pc-windows-msvc", "ARM64"),
}
LIMITS = ("Candidate build identity, notices, native version and packaging only; "
          "application parity, timezone/SDK semantics, system crontab, signing and "
          "published GitHub release discovery require separate acceptance.")
REQUIRED_COMMANDS = frozenset(("controller-tests", "notice-tests", "notice-freshness",
    "normal-build-metadata", "release-build", "release-helper-tests", "native-release-version",
    "package-aliases", "source-clean", HISTORY.CAPTURE_NAME))
MUSL_FLAGS = ("-Clinker-flavor=ld.lld -Clink-self-contained=yes -Ctarget-feature=+crt-static "
              "-Clink-arg=--fix-cortex-a53-843419")
MUSL_OBJECTS = frozenset(("libc.a", "crt1.o", "Scrt1.o", "rcrt1.o", "crti.o", "crtn.o",
                          "crtbegin.o", "crtbeginS.o", "crtend.o", "crtendS.o"))


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


class Run:
    def __init__(self, evidence):
        self.state = evidence.resolve()
        # A reused directory must not turn an old executable into linked proof.
        self.state.mkdir(parents=True, exist_ok=False)
        self.reports = self.state / "reports"
        self.reports.mkdir()
        self.commands = []
        self.failures = []
        self.env = dict(os.environ)
        for key in ("CRON_PERSON_BUILD_VERSION", "CRON_PERSON_REQUIRE_LINKED_RELEASE",
                    "CRON_PERSON_RUST_RELEASE_BINARY", "CRON_PERSON_RUST_RELEASE_VERSION",
                    "CRON_PERSON_RUST_RELEASE_TARGET"):
            self.env.pop(key, None)

    def attempt(self, name, operation):
        try:
            return operation()
        except Exception as error:  # noqa: BLE001 -- retain unexpected stage failures and continue independent checks.
            message = RELEASE.failure_message(error)
            self.failures.append({"name": name, "error": message})
            (self.reports / (name + "-failure.log")).write_text(message + "\n", encoding="utf-8")
            return None

    def command(self, name, argv, timeout=300, env=None):
        argv = [str(value) for value in argv]
        started = time.monotonic()
        stdout, stderr, status = b"", b"", None
        try:
            result = RELEASE.run_owned(argv, env=self.env if env is None else env,
                                       timeout=timeout, capture=True,
                                       cleanup_success=name == "existing-go-release-verifier")
            stdout, stderr, status = result.stdout, result.stderr, result.returncode
            return stdout
        except BaseException as error:
            stdout, stderr = getattr(error, "stdout", None) or b"", getattr(error, "stderr", None) or b""
            status = getattr(error, "returncode", None)
            raise
        finally:
            (self.reports / (name + ".stdout.log")).write_bytes(stdout)
            (self.reports / (name + ".stderr.log")).write_bytes(stderr)
            self.commands.append({"name": name, "argv": argv, "status": status,
                                  "seconds": round(time.monotonic() - started, 3)})

    def check(self, name, argv, timeout=300, env=None):
        return self.attempt(name, lambda: self.command(name, argv, timeout, env))


def source_snapshot(run):
    paths = run.command("source-paths", ["git", "ls-files", "-z"]).split(b"\0")
    names = sorted(path.decode("utf-8") for path in paths if path and (
        path.startswith((b"rust/", b"cmd/cron-person/dashboard-assets/"))
        or path.startswith(b"scripts/") and b"rust" in path
        or path.startswith(b"scripts/verify-release/")
        or path in (b"README.md", b"LICENSE", b".github/workflows/rust-release-qualification.yml")))
    return {name: digest(ROOT / name) for name in names}


def qualification_version(revision):
    if len(revision) != 40 or any(char not in "0123456789abcdef" for char in revision):
        raise RELEASE.ReleaseError("expected a full Git SHA-1 source revision")
    return RELEASE.validate_version("1.2.3-qualification.1+" + revision[:12])


def source_version(run, revision, tag=None):
    if not tag:
        return qualification_version(revision)
    if not tag.startswith("v"):
        raise RELEASE.ReleaseError("release tag must start with v")
    version = RELEASE.validate_version(tag[1:])
    target = run.command("source-tag-target", ["git", "rev-parse", "--verify",
                         "refs/tags/" + tag + "^{commit}"]).decode("ascii").strip()
    if target != revision:
        raise RELEASE.ReleaseError("release tag must point to the checked-out source revision")
    return version


def verify_packaged_notices(archives):
    expected = {name: (ROOT / name).read_bytes() for name in (
        "rust/go-timezone-rs/NOTICES.md", "rust/go-timezone-rs/LICENSE",
        "rust/app/THIRD_PARTY_NOTICES.txt", "cmd/cron-person/dashboard-assets/THIRD_PARTY_NOTICES.txt")}
    for path in archives:
        if path.name.endswith(".zip"):
            with zipfile.ZipFile(path) as archive:
                for name, data in expected.items():
                    matches = [entry for entry in archive.infolist() if entry.filename == name]
                    if len(matches) != 1 or matches[0].file_size != len(data) or archive.read(matches[0]) != data:
                        raise RELEASE.ReleaseError(f"{path.name}: required notice bytes differ: {name}")
        else:
            with tarfile.open(path, "r:gz") as archive:
                for name, data in expected.items():
                    matches = [entry for entry in archive.getmembers() if entry.name == name]
                    if len(matches) != 1 or not matches[0].isfile() or matches[0].size != len(data):
                        raise RELEASE.ReleaseError(f"{path.name}: required notice missing or malformed: {name}")
                    with archive.extractfile(matches[0]) as stream:
                        if stream.read() != data:
                            raise RELEASE.ReleaseError(f"{path.name}: required notice bytes differ: {name}")
    return {name: hashlib.sha256(data).hexdigest() for name, data in expected.items()}


def self_contained_musl(run, host, target):
    # Rust 1.100 ships the linker and musl CRT objects. No host package install
    # or C-driver emulation is required for this Rust-only target dependency graph.
    sysroot = Path(run.command("rust-sysroot", ["rustc", "--print", "sysroot"]).decode().strip())
    linker = sysroot / "lib" / "rustlib" / host / "bin" / "rust-lld"
    objects = sysroot / "lib" / "rustlib" / target.triple / "lib" / "self-contained"
    if not linker.is_file() or not objects.is_dir():
        raise RELEASE.ReleaseError("pinned native compiler linker or musl self-contained objects are missing")
    contents = {path.name: digest(path) for path in sorted(objects.iterdir()) if path.is_file()}
    if not MUSL_OBJECTS.issubset(contents):
        raise RELEASE.ReleaseError("musl self-contained CRT/library inventory is incomplete")
    version = run.command("bundled-musl-linker", [linker, "-flavor", "gnu", "--version"]).decode()
    run.env["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER"] = str(linker)
    run.env["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS"] = MUSL_FLAGS
    return {"path": str(linker), "sha256": digest(linker), "version": version,
            "target_rustflags": MUSL_FLAGS, "self_contained_objects": contents}


def identity(run, target):
    host, arch = HOSTS[target.key]
    native_os = {"Linux": "linux", "Darwin": "darwin", "Windows": "windows"}.get(platform.system())
    native_arch = {"x86_64": "amd64", "amd64": "amd64", "arm64": "arm64",
                   "aarch64": "arm64"}.get(platform.machine().lower())
    if (native_os, native_arch) != (target.goos, target.goarch) or os.environ.get("RUNNER_ARCH") != arch:
        raise RELEASE.ReleaseError("Python OS/architecture and RUNNER_ARCH must match the native release target")
    rustc = run.command("rustc-identity", ["rustc", "-vV"]).decode("utf-8")
    if f"host: {host}\n" not in rustc or not rustc.startswith(f"rustc {TOOLCHAIN} "):
        raise RELEASE.ReleaseError("Rust compiler version or host differs from the pinned native toolchain")
    run.command("cargo-identity", ["cargo", "--version"])
    run.command("uv-identity", ["uv", "--version"])
    linker = self_contained_musl(run, host, target) if target.static_elf else None
    return {"host_triple": host, "release_triple": target.triple, "bundled_musl_linker": linker,
            "runner_arch": arch, "python": sys.version, "platform": platform.platform(),
            "rustc": rustc, "toolchain": TOOLCHAIN,
            "run_id": os.environ.get("GITHUB_RUN_ID"),
            "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT")}


def native(evidence, target_key, tag=None):
    run = Run(evidence)
    target = RELEASE.target_for(target_key)
    result = {"target": target.key, "triple": target.triple, "profile": PROFILE,
              "complete": False, "limits": LIMITS}
    try:
        revision = run.command("source-revision", ["git", "rev-parse", "HEAD"]).decode().strip()
        version = source_version(run, revision, tag)
        result.update(revision=revision, version=version, sources=source_snapshot(run))
        result["identity"] = run.attempt("native-identity", lambda: identity(run, target))
        # Use the already provisioned compiler. A stale launcher must fail the
        # pinned identity check instead of fetching or switching toolchains.
        run.env["GOTOOLCHAIN"] = "local"
        result["history_build"] = HISTORY.capture(run.command, run.env)
        helper = [sys.executable, "-B", "scripts/rust_release.py"]
        run.check("controller-tests", [sys.executable, "-B", "-W", "error::ResourceWarning",
                  "rust/reference/test_release_qualification.py"])
        run.check("notice-tests", [sys.executable, "-B", "-W", "error::ResourceWarning",
                  "scripts/test_rust_notices.py"])
        run.check("notice-freshness", [sys.executable, "-B", "scripts/rust_notices.py", "--check"])
        # Normal build metadata is independent of release compilation and has no
        # version override. On Linux ARM64 this is the GNU native host profile.
        run.check("normal-build-metadata", ["cargo", "test", "--manifest-path", "rust/app/Cargo.toml",
                  "--locked", "--offline", "--test", "build_metadata"], 1200)
        binary = run.state / "binary" / target.executable
        target_dir = Path(run.env["CARGO_TARGET_DIR"]).resolve()
        result["build_plan"] = RELEASE.build_plan(target, version, target_dir, binary)
        result["linker_environment"] = {key: value for key, value in run.env.items()
            if key.startswith("CARGO_TARGET_") and key.endswith(("_LINKER", "_RUSTFLAGS"))}
        run.check("release-build", [*helper, "build", "--target", target.key, "--version", version,
                  "--target-dir", target_dir, "--output", binary], 2100)
        # Always execute linked tests, even if build failed or the file is absent.
        linked_env = dict(run.env, CRON_PERSON_REQUIRE_LINKED_RELEASE="1",
                          CRON_PERSON_RUST_RELEASE_BINARY=str(binary),
                          CRON_PERSON_RUST_RELEASE_VERSION=version,
                          CRON_PERSON_RUST_RELEASE_TARGET=target.key)
        run.check("release-helper-tests", [sys.executable, "-B", "-W", "error::ResourceWarning",
                  "scripts/test_rust_release.py"], 600, linked_env)
        verified = run.check("native-release-version", [*helper, "verify-binary", "--target", target.key,
                             "--version", version, "--binary", binary, "--run"])
        if verified is not None:
            result["binary"] = json.loads(verified)
        # Packaging verifies identity again; missing or wrong binaries cannot package.
        packaged = run.check("package-aliases", [*helper, "package", "--target", target.key,
                             "--version", version, "--binary", binary,
                             "--directory", run.state / "archives"])
        if packaged is not None:
            result["archives"] = {name: digest(run.state / "archives" / name)
                                  for name in json.loads(packaged)}
            result["notices"] = run.attempt("packaged-notices", lambda: verify_packaged_notices(
                [run.state / "archives" / name for name in result["archives"]]))
        run.check("source-clean", ["git", "diff", "--exit-code"])
        if result["sources"] != source_snapshot(run):
            raise RELEASE.ReleaseError("release input bytes changed during qualification")
        result["complete"] = True
    except Exception as error:  # noqa: BLE001 -- retain native evidence before cleanup on any failed qualification.
        run.failures.append({"name": "native-qualification", "error": RELEASE.failure_message(error)})
    finally:
        result.update(failures=run.failures, commands=run.commands)
        write_json(run.reports / "native-result.json", result)
    return run.failures


def host_reports(directory, revision, version):
    """Require one successful same-source proof per host before aggregate acceptance."""
    reports = {}
    failures = []
    for path in sorted(directory.rglob("native-result.json")):
        try:
            value = json.loads(path.read_text(encoding="utf-8"))
            target = RELEASE.target_for(value["target"])
            if target.key in reports:
                raise RELEASE.ReleaseError("duplicate native host proof")
            reports[target.key] = value
            if not all(isinstance(value.get(key), dict) for key in ("identity", "binary", "sources", "notices", "archives")):
                raise RELEASE.ReleaseError("native host proof contains malformed metadata")
            HISTORY.validate_identity(value.get("history_build"))
            if (not value.get("complete") or value.get("failures") != []
                    or value.get("revision") != revision or value.get("version") != version
                    or value.get("triple") != target.triple or value.get("profile") != PROFILE
                    or not value.get("identity") or not value.get("sources")
                    or value.get("identity", {}).get("host_triple") != HOSTS[target.key][0]
                    or value.get("identity", {}).get("release_triple") != target.triple
                    or value.get("identity", {}).get("runner_arch") != HOSTS[target.key][1]
                    or value.get("binary", {}).get("target") != target.triple
                    or value.get("binary", {}).get("version") != version
                    or not value.get("notices")
                    or value.get("binary", {}).get("native_version_executed") is not True):
                raise RELEASE.ReleaseError("native host proof is incomplete, failed or describes different inputs")
            if set(value.get("archives", {})) != set(target.archives(version)):
                raise RELEASE.ReleaseError("native host proof must identify both archive aliases")
            if target.static_elf:
                linker = value["identity"].get("bundled_musl_linker")
                if (not isinstance(linker, dict) or not linker.get("sha256")
                        or linker.get("target_rustflags") != MUSL_FLAGS
                        or not MUSL_OBJECTS.issubset(linker.get("self_contained_objects", {}))):
                    raise RELEASE.ReleaseError("native ARM64 proof lacks the pinned self-contained linker/CRT identity")
            commands = value.get("commands")
            if (not isinstance(commands, list) or not all(isinstance(entry, dict) for entry in commands)
                    or not REQUIRED_COMMANDS.issubset({entry.get("name") for entry in commands})
                    or any(type(entry.get("status")) is not int or entry["status"] != 0 for entry in commands)):
                raise RELEASE.ReleaseError("native host proof is missing a successful mandatory command")
            captures = [entry for entry in commands if entry.get("name") == HISTORY.CAPTURE_NAME]
            if len(captures) != 1 or captures[0].get("argv") != list(HISTORY.CAPTURE_ARGV):
                raise RELEASE.ReleaseError("native host proof lacks the exact Go timezone environment capture command")
        except (OSError, ValueError, KeyError, TypeError) as error:
            failures.append(f"{path.name} ({path.parent.name}): {error}")
    if set(reports) != set(HOSTS):
        failures.append(f"native host proof inventory differs: missing={sorted(set(HOSTS) - set(reports))}")
    if reports and len({json.dumps(value.get("sources"), sort_keys=True) for value in reports.values()}) != 1:
        failures.append("native hosts did not build identical source bytes")
    if failures:
        raise RELEASE.ReleaseError("\n".join(failures))
    return reports


def archive_verifier_artifact(output, manifest):
    """Use the actual native compiler artifact, never a guessed target path."""
    matches = []
    for line in output.split(b"\n"):
        if not line.startswith(b"{"):
            continue
        event = json.loads(line)
        target = event.get("target", {})
        if (event.get("reason") != "compiler-artifact" or not event.get("executable")
                or target.get("name") != "verify-release-probe"):
            continue
        path = Path(event["executable"])
        if (Path(event["manifest_path"]).resolve() != manifest.resolve()
                or target.get("kind") != ["bin"]
                or Path(target["src_path"]).resolve() != manifest.parent.resolve() / "src/probe.rs"
                or "characterization" not in event.get("features", [])
                or not path.is_absolute() or path.is_symlink() or not path.is_file()):
            raise RELEASE.ReleaseError("untrusted native release verifier Cargo attribution")
        matches.append({"path": str(path.resolve()), "sha256": digest(path),
                        "manifest": str(manifest.resolve()), "target": target,
                        "package_id": event["package_id"], "features": event["features"]})
    if len(matches) != 1:
        raise RELEASE.ReleaseError("Cargo must report exactly one actual native release verifier")
    return matches[0]


def build_archive_verifier(run):
    native = identity(run, RELEASE.target_for("linux/amd64"))
    host = native["host_triple"]
    compiler = Path(run.command("native-rustc-path", ["rustup", "which", "rustc",
                    "--toolchain", f"{TOOLCHAIN}-{host}"]).decode().strip())
    if not compiler.is_absolute() or compiler.is_symlink() or not compiler.is_file():
        raise RELEASE.ReleaseError("pinned native Rust compiler path is not an actual regular file")
    actual = run.command("native-rustc-identity", [compiler, "-vV"]).decode()
    if actual != native["rustc"]:
        raise RELEASE.ReleaseError("Cargo Rust compiler differs from the verified native compiler")
    run.env.update(RUSTC=str(compiler), RUSTC_WRAPPER="", RUSTC_WORKSPACE_WRAPPER="")
    run.env["GOTOOLCHAIN"] = "local"
    timezone = HISTORY.capture(run.command, run.env)
    write_json(run.reports / "verifier-timezone-build.json", timezone)
    manifest = ROOT / "rust/verify-release-rs/Cargo.toml"
    output = run.command("build-native-release-verifier", [
        "cargo", "build", "--manifest-path", manifest, "--locked", "--offline",
        "--target", host,
        "--no-default-features", "--features", "characterization", "--bin", "verify-release-probe",
        "--message-format=json"], 1200)
    proof = archive_verifier_artifact(output, manifest)
    if RELEASE.object_target(RELEASE.read_binary(Path(proof["path"]))) != ("linux", "amd64"):
        raise RELEASE.ReleaseError("Cargo-attributed release verifier is not a native Linux x64 executable")
    proof["native_identity"] = dict(native, compiler_path=str(compiler), compiler_sha256=digest(compiler))
    write_json(run.reports / "rust-verifier-artifact.json", proof)
    return proof


def aggregate(evidence, assets, reports, tag=None):
    run = Run(evidence)
    result = {"complete": False, "limits": LIMITS, "foreign_execution": False}
    try:
        revision = run.command("source-revision", ["git", "rev-parse", "HEAD"]).decode().strip()
        version = source_version(run, revision, tag)
        result.update(revision=revision, version=version, sources=source_snapshot(run))
        hosts = run.attempt("native-host-proofs", lambda: host_reports(reports, revision, version))
        helper = [sys.executable, "-B", "scripts/rust_release.py"]
        # Inventory checks preserve each individual missing/malformed asset error.
        run.check("all-target-checksums", [*helper, "checksums", "--version", version,
                  "--directory", assets])
        inspected = run.check("all-target-verify-assets", [*helper, "verify-assets", "--version", version,
                              "--directory", assets])
        # The same actual HTTP archive fixture calls both production verifiers.
        # A failed Rust build must not suppress the independent Go control.
        proof = run.attempt("native-release-verifier", lambda: build_archive_verifier(run))
        verifier_env = dict(run.env, CRON_PERSON_REQUIRE_NATIVE_RELEASE_ASSETS="1",
                            CRON_PERSON_NATIVE_RELEASE_ASSETS=str(assets.resolve()),
                            CRON_PERSON_NATIVE_RELEASE_VERSION=version,
                            CRON_PERSON_REQUIRE_RUST_RELEASE_VERIFIER="1",
                            CRON_PERSON_RUST_RELEASE_EVIDENCE=str(run.reports),
                            CRON_PERSON_RUST_RELEASE_VERIFIER=proof["path"] if proof else "")
        run.check("existing-go-release-verifier", ["go", "test", "-v", "-count=1", "-timeout=180s",
                  "-run", "^TestNativeReleaseAssets$", "./scripts/verify-release"], 600, verifier_env)
        if proof is not None:
            if digest(Path(proof["path"])) != proof["sha256"]:
                raise RELEASE.ReleaseError("native release verifier changed during archive acceptance")
            result["rust_verifier"] = proof
        if inspected is not None:
            result["assets"] = json.loads(inspected)
        if hosts is not None:
            result["native_hosts"] = hosts
            for target, proof in hosts.items():
                for name, expected in proof["archives"].items():
                    if not (assets / name).is_file() or digest(assets / name) != expected:
                        run.failures.append({"name": "archive-provenance", "error": f"{target}: {name} differs from native host bytes"})
        run.check("source-clean", ["git", "diff", "--exit-code"])
        if result["sources"] != source_snapshot(run):
            raise RELEASE.ReleaseError("archive qualification input bytes changed during execution")
        result["complete"] = not run.failures
    except RELEASE.CommandCancelled as error:
        result["cancelled_signal"] = error.number
        run.failures.append({"name": "aggregate-cancelled", "error": RELEASE.failure_message(error)})
        raise
    except Exception as error:  # noqa: BLE001 -- retain aggregate evidence before cleanup on any failed qualification.
        run.failures.append({"name": "aggregate-qualification", "error": RELEASE.failure_message(error)})
    finally:
        result.update(failures=run.failures, commands=run.commands)
        write_json(run.reports / "aggregate-result.json", result)
    return run.failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="phase", required=True)
    host = commands.add_parser("native")
    host.add_argument("--evidence", type=Path, required=True)
    host.add_argument("--target", choices=HOSTS, required=True)
    host.add_argument("--tag", help="Existing v-prefixed release tag pointing to this checkout")
    joined = commands.add_parser("aggregate")
    joined.add_argument("--evidence", type=Path, required=True)
    joined.add_argument("--assets", type=Path, required=True)
    joined.add_argument("--reports", type=Path, required=True)
    joined.add_argument("--tag", help="Existing v-prefixed release tag pointing to this checkout")
    args = parser.parse_args()
    try:
        errors = native(args.evidence, args.target, args.tag) if args.phase == "native" else aggregate(
            args.evidence, args.assets.resolve(), args.reports.resolve(), args.tag)
    except RELEASE.CommandCancelled as error:
        print(RELEASE.failure_message(error), file=sys.stderr)
        return 128 + error.number
    for error in errors:
        print(f"{error['name']}: {error['error']}", file=sys.stderr)
    return bool(errors)


if __name__ == "__main__":
    sys.exit(main())
