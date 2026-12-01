"""Run the assembled CLI suite on its actual native host, retaining every failure.

Invoke with uv run --no-project python. Setup fetches dependencies; all qualification
commands are offline. The POSIX recorded CLI replay remains a separate Linux lane.
"""
import argparse
import importlib.util
import json
import os
import re
import signal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "release_qualification", Path(__file__).with_name("release-qualification.py"))
RELEASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RELEASE)
HISTORY_SPEC = importlib.util.spec_from_file_location(
    "history_build", Path(__file__).with_name("history-build.py"))
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)
SUMMARY = re.compile(
    r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;",
    re.MULTILINE)
WINDOWS_EMPTY = {
    "history": "Existing application history suite is cfg(unix); portable library history is separate.",
    "crontab": "Unix process/signal suite; Windows sync/uninstall execute in crontab_windows.",
    "app_cases": "The frozen fixture corpus requires POSIX shell and file modes; portable Windows CLI tests execute separately.",
}
UNIX_EMPTY = {
    "crontab_windows": "Windows batch-process CLI suite; Unix sync/uninstall execute in crontab.",
}
LIMITS = (
    "Assembled native application tests and fresh Go matrices only. The Linux 556-case "
    "recording, coverage/gates, release archives, real cron, SDK and UI evidence are separate. "
    "Windows terminal/dashboard cancellation and Unix-only suite gaps remain explicit.")


def cargo(verb, triple, *arguments, manifest="rust/app/Cargo.toml"):
    command = ["cargo", verb, "--manifest-path", manifest]
    if verb != "fmt":
        command += ["--locked", "--offline", "--target", triple]
    return command + list(arguments)


def test_counts(data, allow_empty=False, expected_passed=None):
    summaries = SUMMARY.findall(data.decode("utf-8", errors="replace"))
    if len(summaries) != 1:
        raise ValueError("expected exactly one actual test harness summary")
    passed, failed, ignored = map(int, summaries[0])
    if failed or not passed and not allow_empty:
        raise ValueError(f"test harness did not pass executed cases: {passed}/{failed}/{ignored}")
    if expected_passed is not None and passed != expected_passed:
        raise ValueError(f"expected {expected_passed} executed cases, observed {passed}")
    return {"passed": passed, "failed": failed, "ignored": ignored}


def suite_contract(name, goos):
    empty = (WINDOWS_EMPTY if goos == "windows" else UNIX_EMPTY).get(name)
    expected = 3 if name == "crontab_windows" and goos == "windows" else None
    return empty, expected


def configure(run):
    for key in (
        "GOOS", "GOARCH", "GOTMPDIR", "CARGO_BUILD_TARGET", "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS", "CRON_PERSON_BUILD_VERSION",
        "RUST_ANYTHING_UNIT_HELP", "RUST_ANYTHING_FALLBACK_LOG",
        "HISTORY_GO_REFERENCE", "EXECUTION_GO_REFERENCE", "ATTACHMENT_GO_REFERENCE",
    ):
        run.env.pop(key, None)
    for key in list(run.env):
        if key.startswith(("RUST_ANYTHING_UNIT_", "CARGO_TARGET_")) and key != "CARGO_TARGET_DIR":
            run.env.pop(key)
    run.env.update(GOPROXY="off", GOTOOLCHAIN="local", CARGO_NET_OFFLINE="true",
                   CARGO_TERM_COLOR="never", PYTHONUTF8="1", PYTHONIOENCODING="utf-8")
    run.env["CARGO_TARGET_DIR"] = str(
        Path(run.env.get("CARGO_TARGET_DIR", ROOT / ".cache/application-native")).resolve())
    reference = ROOT / "bin" / ("cron-person-go-reference.exe" if os.name == "nt"
                                else "cron-person-go-reference")
    run.env["CRON_PERSON_TEST_GO_REFERENCE"] = str(reference)
    missing = run.state / "absent-native-go-reference"
    if missing.exists() or missing.is_symlink():
        raise ValueError("native fallback guard path must be absent")
    run.env["CRON_PERSON_GO_REFERENCE"] = str(missing)
    return reference


def source_snapshot(run):
    names = run.command("source-paths", [
        "git", "ls-files", "-z", "--", "go.mod", "go.sum", "cmd", "internal",
        "rust", "scripts", ".github/workflows",
    ]).split(b"\0")
    return {name.decode("utf-8"): RELEASE.digest(ROOT / name.decode("utf-8"))
            for name in names if name}


def native_identity(run, target):
    # This checks the actual Python OS/architecture, RUNNER_ARCH and rustc host,
    # then configures the pinned native ARM64 compiler's bundled musl linker.
    result = RELEASE.identity(run, target)
    actual = run.command("go-native-identity", [
        "go", "env", "GOHOSTOS", "GOHOSTARCH", "GOOS", "GOARCH",
    ]).decode().split()
    expected = [target.goos, target.goarch] * 2
    if actual != expected:
        raise ValueError(f"Go host/build identity {actual} differs from {expected}")
    result["go"] = actual
    if target.goos == "windows":
        powershell = Path(run.env["SYSTEMROOT"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        if not powershell.is_file():
            raise ValueError("the original absolute Windows PowerShell executable is absent")
        output = run.command("windows-powershell-identity", [
            powershell, "-NoProfile", "-NonInteractive", "-Command",
            ("[ordered]@{Path=(Get-Process -Id $PID).Path;"
            "Version=$PSVersionTable.PSVersion.ToString();"
            "Is64BitProcess=[Environment]::Is64BitProcess}|ConvertTo-Json -Compress"),
        ])
        observed = json.loads(output.decode("utf-8-sig"))
        if Path(observed["Path"]) != powershell or not observed["Is64BitProcess"]:
            raise ValueError("the actual task shell is not the expected 64-bit Windows PowerShell")
        result["powershell"] = dict(observed, sha256=RELEASE.digest(powershell))
    return result


def qualify(evidence, target_key):
    run = RELEASE.Run(evidence)
    target = RELEASE.RELEASE.target_for(target_key)
    reference = configure(run)
    result = {"target": target.key, "triple": target.triple, "complete": False,
              "limits": LIMITS, "tests": {}, "explicit_empty_suites": {}}

    def tests(name, arguments, allow_empty=False, expected_passed=None, manifest="rust/app/Cargo.toml"):
        output = run.check(name, cargo("test", target.triple, *arguments, manifest=manifest), 600)
        if output is not None:
            counts = run.attempt(name + "-counts", lambda: test_counts(
                output, allow_empty, expected_passed))
            if counts is not None:
                result["tests"][name] = counts

    try:
        result["revision"] = run.command("revision", ["git", "rev-parse", "HEAD"]).decode().strip()
        result["sources"] = source_snapshot(run)
        # A failed identity stops dependent execution; foreign builds are not native proof.
        result["identity"] = native_identity(run, target)
        result["history_build"] = HISTORY.capture(run.command, run.env)
        reference.parent.mkdir(exist_ok=True)
        run.command("build-native-go-reference", [
            "go", "build", "-o", reference, "./cmd/cron-person",
        ], 900)
        result["go_reference"] = {
            "sha256": RELEASE.digest(reference),
            "build_info": run.command("go-reference-build-info", [
                "go", "version", "-m", reference,
            ]).decode("utf-8"),
        }
        result["timezone_oracle"] = HISTORY.oracle(run.command, run.env, reference.parent)
        run.check("app-format", ["cargo", "fmt", "--manifest-path",
                  "rust/app/Cargo.toml", "--all", "--", "--check"])
        run.check("app-build", cargo("build", target.triple), 1200)
        run.check("app-clippy", cargo("clippy", target.triple, "--all-targets", "--",
                                    "-D", "warnings"), 1200)
        shared = "rust/go-timezone-rs/Cargo.toml"
        run.check("shared-timezone-format", cargo("fmt", target.triple, "--all", "--", "--check", manifest=shared))
        run.check("shared-timezone-clippy", cargo("clippy", target.triple, "--all-targets", "--",
                  "-D", "warnings", manifest=shared), 1200)
        tests("shared-timezone-unit", ["--lib"], manifest=shared)
        binary = Path(run.env["CARGO_TARGET_DIR"]) / target.triple / "debug" / target.executable
        if binary.is_file():
            # No version/help fallback can pass this probe: the Go path is absent.
            missing = run.state / "missing-go-reference"
            fallback = run.state / "native-version-fallback.log"
            fallback.write_bytes(b"")
            environment = dict(run.env, CRON_PERSON_GO_REFERENCE=str(missing),
                               RUST_ANYTHING_FALLBACK_LOG=str(fallback), AGENT="1")
            output = run.check("native-version", [binary, "--version"], env=environment)
            expected = run.command("go-reference-version", [reference, "--version"])
            if output is not None:
                if output != expected or fallback.read_bytes():
                    raise ValueError("native binary version differs or uses Go fallback")
                result["native_binary"] = {
                    "sha256": RELEASE.digest(binary), "version_stdout": output.decode("utf-8"),
                    "go_fallback_bytes": len(fallback.read_bytes()),
                }
        else:
            run.failures.append({"name": "native-binary", "error": "current native executable absent"})
        # The app's private history formatter and shared timezone comparisons
        # execute here on every host; an empty binary target is no longer valid.
        tests("app-unit", ["--bin", "cron-person"])
        targets = sorted(path.stem for path in (ROOT / "rust/app/tests").glob("*.rs"))
        result["integration_targets"] = targets
        for name in targets:
            empty, expected = suite_contract(name, target.goos)
            if empty:
                result["explicit_empty_suites"][name] = empty
            tests("app-" + name, ["--test", name], bool(empty), expected)
        if target.goos == "windows":
            tests("windows-attachment-tree", [
                "--test", "attachment",
                "windows::recorder_and_task_tree_are_removed_after_foreground_failure_or_timeout",
                "--", "--exact", "--nocapture",
            ], expected_passed=1)
            tests("windows-console-shutdown", [
                "--test", "attachment", "windows::ctrl_break_",
                "--", "--test-threads=1", "--nocapture",
            ], expected_passed=3)
        for name in ("help", "help_parser", "completion"):
            tests("fresh-go-" + name, ["--test", name, "--", "--ignored"])
        if result["sources"] != source_snapshot(run):
            raise ValueError("source bytes changed during native qualification")
        run.check("source-clean", ["git", "diff", "--exit-code"])
        result["complete"] = not run.failures
    except BaseException as error:
        run.failures.append({"name": "qualification", "error": RELEASE.RELEASE.failure_message(error)})
        if not isinstance(error, Exception):
            raise
    finally:
        result["failures"] = run.failures
        result["commands"] = run.commands
        RELEASE.write_json(run.reports / "application-native-result.json", result)
    return run.failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--target", choices=RELEASE.HOSTS, required=True)
    arguments = parser.parse_args()
    def cancel(number, _frame):
        raise RELEASE.RELEASE.CommandCancelled(number)
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        failures = qualify(arguments.evidence, arguments.target)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)
    for failure in failures:
        print(f"{failure['name']}: {failure['error']}")
    return bool(failures)


if __name__ == "__main__":
    raise SystemExit(main())
