"""Paired process-boundary measurements of the original capacity workloads.

Both candidates execute the same authorized files. Fixture construction, snapshot
restoration and output validation are outside the measured process duration.
"""

import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


COUNTS = (10, 100, 1000)
OPERATIONS = ("status", "task-list", "crontab-show", "hook-export", "allow")
REPETITIONS = 5
CRONRC = ("APP_ENV=production\nPATH=/usr/local/bin:/usr/bin:/bin\n" + "".join(
    f"{number * 5} */2 * * * ./scripts/task-{number}.sh --verbose\n"
    for number in range(10))).encode()


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def validate(rows):
    expected = {(count, operation) for count in COUNTS for operation in OPERATIONS}
    if len(rows) != len(expected) or {(row["directories"], row["operation"]) for row in rows} != expected:
        raise ValueError("capacity measurement did not execute every original workload")
    for row in rows:
        if row["equal"] is not True or row["fallbacks"] != 0:
            raise ValueError("capacity measurement has output differences or Go fallback")
        if any(len(row["seconds"][candidate]) != REPETITIONS for candidate in ("go", "rust")):
            raise ValueError("capacity measurement has incomplete paired samples")


def invoke(run, binary, arguments, directory, environment, native=False):
    fallback = Path(environment["RUST_ANYTHING_FALLBACK_LOG"])
    fallback.unlink(missing_ok=True)
    start = time.perf_counter_ns()
    child = subprocess.Popen([str(binary), *map(str, arguments)], cwd=directory, env=environment,
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             start_new_session=True)
    try:
        stdout, stderr = child.communicate(timeout=30)
        elapsed = (time.perf_counter_ns() - start) / 1_000_000_000
        result = child.returncode, stdout, stderr
    finally:
        try:
            run.stop(child)
        finally:
            child.stdout.close()
            child.stderr.close()
    if native and (not fallback.is_file() or fallback.read_bytes()):
        raise ValueError("native capacity invocation did not prove zero Go fallback")
    if result[0]:
        raise ValueError(f"capacity invocation failed: {arguments!r}: {result!r}")
    return result, elapsed


def compare(go, rust, binaries, operation, evidence):
    def normalized(result, binary):
        code, stdout, stderr = result
        if operation == "crontab-show":
            stdout = stdout.replace(os.fsencode(binary), b"<EXECUTABLE>")
        return code, stdout, stderr
    if normalized(go, binaries["go"]) != normalized(rust, binaries["rust"]):
        for name, result in (("go", go), ("rust", rust)):
            (evidence / (name + ".stdout")).write_bytes(result[1])
            (evidence / (name + ".stderr")).write_bytes(result[2])
        raise ValueError(f"capacity {operation} output differs; actual bytes retained in {evidence}")


def measure(run, reference, native):
    evidence = run.state / "capacity"
    evidence.mkdir()
    binaries = {"go": reference.resolve(strict=True), "rust": native.resolve(strict=True)}
    identities = {name: {"path": str(path), "sha256": sha256(path.read_bytes())}
                  for name, path in binaries.items()}
    if identities["go"]["sha256"] == identities["rust"]["sha256"]:
        raise ValueError("capacity candidates must be independently built implementations")
    report = {"boundary": "complete optimized CLI processes; startup, output capture and store I/O included",
              "fixtures": "original ten tasks and two variables per directory",
              "normalization": "only each candidate's executable path in crontab preview",
              "repetitions": REPETITIONS, "warmups": 1, "binaries": identities,
              "results": [], "complete": False, "failures": []}
    started = time.monotonic()
    try:
        with tempfile.TemporaryDirectory(prefix="application-capacity-", dir=run.state.parent) as temporary:
            root = Path(temporary)
            home = root / "home"
            home.mkdir(mode=0o700)
            environment = {key: value for key, value in run.env.items()
                           if not key.startswith(("RUST_ANYTHING_", "CRON_PERSON_"))}
            environment.update(HOME=str(home), USERPROFILE=str(home), AGENT="0", TZ="UTC",
                               XDG_STATE_HOME=str(home / "state"), COLUMNS="80", NO_COLOR="1",
                               CRON_PERSON_GO_REFERENCE=str(root / "missing-go-reference"),
                               RUST_ANYTHING_FALLBACK_LOG=str(root / "fallback.log"))
            versions = {name: invoke(run, binary, ["--version"], root, environment, name == "rust")[0]
                        for name, binary in binaries.items()}
            compare(versions["go"], versions["rust"], binaries, "version", evidence)
            report["version_stdout"] = versions["go"][1].decode("ascii")
            for count in COUNTS:
                prep_start = time.monotonic()
                fixture = root / str(count)
                fixture.mkdir(mode=0o700)
                state = fixture / "state/allowed.json"
                config = fixture / "config.json"
                common = ["--store", str(state), "--config", str(config)]
                for index in range(count):
                    project = fixture / f"project-{index:04d}"
                    project.mkdir(mode=0o700)
                    cronrc = project / ".cronrc"
                    cronrc.write_bytes(CRONRC)
                    cronrc.chmod(0o600)
                    invoke(run, binaries["go"], [*common, "allow", project], fixture, environment)
                snapshot = state.read_bytes()
                records = json.loads(snapshot)
                if len(records) != count or any(record["hash"] != sha256(CRONRC) for record in records):
                    raise ValueError("fresh Go capacity fixture does not authorize every original input")
                preparation = time.monotonic() - prep_start
                commands = {"status": ["status"], "task-list": ["task", "list"],
                            "crontab-show": ["crontab", "show"],
                            "hook-export": ["hook", "export", "bash"], "allow": ["allow", str(project)]}
                for operation in OPERATIONS:
                    row = {"directories": count, "tasks": count * 10, "operation": operation,
                           "fixture_seconds": preparation, "seconds": {"go": [], "rust": []},
                           "equal": False, "fallbacks": 0}
                    report["results"].append(row)
                    output = evidence / f"{count}-{operation}"
                    output.mkdir()
                    for sample in range(REPETITIONS + 1):
                        observed = {}
                        order = ("go", "rust") if sample % 2 == 0 else ("rust", "go")
                        for name in order:
                            state.write_bytes(snapshot)
                            state.chmod(0o600)
                            directory = project if operation == "hook-export" else fixture
                            observed[name], elapsed = invoke(run, binaries[name], [*common, *commands[operation]],
                                                             directory, environment, name == "rust")
                            if sample:
                                row["seconds"][name].append(elapsed)
                        compare(observed["go"], observed["rust"], binaries, operation, output)
                        if operation == "hook-export" and observed["go"][1:] != (b"", b""):
                            raise ValueError("authorized prompt hook capacity workload was not silent")
                    row["equal"] = True
                    row["median_seconds"] = {name: statistics.median(values) for name, values in row["seconds"].items()}
                    row["go_over_rust"] = row["median_seconds"]["go"] / row["median_seconds"]["rust"]
                    row["output"] = {name: {"stdout_sha256": sha256(result[1]), "stdout_bytes": len(result[1]),
                                           "stderr_sha256": sha256(result[2]), "stderr_bytes": len(result[2])}
                                     for name, result in observed.items()}
        validate(report["results"])
        report["complete"] = True
    except BaseException as error:
        report["failures"].append(str(error))
        raise
    finally:
        report["seconds"] = time.monotonic() - started
        (evidence / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    return report
