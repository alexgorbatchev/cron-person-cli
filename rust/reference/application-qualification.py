"""Qualify the assembled migration CLI against a fresh, attributed Go executable.

Invoke with uv run --no-project python. Dependency fetching belongs to setup;
qualification runs offline and retains failures instead of treating fallback as a pass.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
from types import SimpleNamespace


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("native_ci", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NATIVE)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def qualify(evidence):
    run = NATIVE.Run(SimpleNamespace(evidence=evidence, target="x86_64-unknown-linux-gnu",
                                     goos="linux", goarch="amd64", runner_arch="X64"))
    failures = []
    complete = False

    def check(name, argv, timeout=360):
        try:
            return run.command(name, argv, timeout=timeout)
        except Exception as error:
            (run.state / (name + "-failure.log")).write_text(str(error) + "\n")
            failures.append({"name": name, "error": str(error)})
            return None

    try:
        run.identity()
        identity_path = run.state / "identity.json"
        identity = json.loads(identity_path.read_text())
        identity.pop("coverage_limits", None)
        identity["scope"] = "assembled application on native Linux x64; library and other host qualification are separate"
        identity_path.write_text(json.dumps(identity, indent=2) + "\n")
        tracked = run.command("tracked-source-paths", ["git", "ls-files", "-z"])
        sources = sorted(path.decode() for path in tracked.split(b"\0") if path and (
            path in (b"go.mod", b"go.sum") or
            path.endswith(b".go") and path.startswith((b"cmd/", b"internal/")) or
            path.startswith(b"cmd/cron-person/dashboard-assets/")))
        before = {name: digest(ROOT / name) for name in sources}
        reference = ROOT / "bin/cron-person-go-reference"
        reference.parent.mkdir(exist_ok=True)
        built = check("build-current-go-reference", ["go", "build", "-o", reference,
                                                     "./cmd/cron-person"])
        if built is None:
            return failures
        provenance = {"sources": before, "binary_sha256": digest(reference),
                      "go_build_info": run.command("go-build-info", ["go", "version", "-m", reference]).decode()}
        (run.state / "go-reference.json").write_text(json.dumps(provenance, indent=2) + "\n")
        for key in ("CRON_PERSON_GO_REFERENCE", "HISTORY_GO_REFERENCE", "EXECUTION_GO_REFERENCE"):
            run.env[key] = str(reference)
        cargo = ["cargo", "--manifest-path", "rust/app/Cargo.toml"]
        # Cargo's verb precedes its manifest argument.
        def command(verb, *args):
            return [cargo[0], verb, *cargo[1:], *args]
        check("app-format", command("fmt", "--all", "--", "--check"))
        check("app-binary", command("build", "--locked", "--offline"), 900)
        check("app-clippy", command("clippy", "--locked", "--offline", "--all-targets", "--", "-D", "warnings"), 900)
        check("app-tests", command("test", "--locked", "--offline", "--no-fail-fast"), 900)
        for suite in ("help", "help_parser", "completion"):
            check("app-" + suite + "-fresh-go", command("test", "--locked", "--offline",
                  "--test", suite, "--", "--ignored"), 600)
        after = {name: digest(ROOT / name) for name in sources}
        if before != after:
            raise RuntimeError("Go reference sources changed during qualification")
        check("qualification-left-source-clean", ["git", "diff", "--exit-code"])
        complete = True
    except Exception as error:
        failures.append({"name": "qualification", "error": str(error)})
    finally:
        (run.state / "application-result.json").write_text(
            json.dumps({"complete": complete, "failures": failures, "commands": run.results,
                        "acceptance": "Linux assembled CLI only; six-host and standalone acceptance remain required"},
                       indent=2) + "\n")
    return failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    arguments = parser.parse_args()
    errors = qualify(arguments.evidence)
    for error in errors:
        print(f"{error['name']}: {error['error']}")
    raise SystemExit(bool(errors))
