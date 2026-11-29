"""Bounded first-party instrumentation using the existing dependency artifacts."""
import gzip
import hashlib
import json
import os
import shutil
import signal
import subprocess
import tempfile
import time
from pathlib import Path

root = Path.cwd()
state = root / ".state/dashboard-native-4417"
target = root / ".cache/rust-source-attribution-target"
owned = target / "debug/build/dashboard-rs"
scratch = Path(tempfile.mkdtemp(prefix="dashboard-native-coverage-", dir=root / ".tmp"))
wrapper = state / "coverage-wrapper.py"
wrapper.chmod(0o755)
before = {p for p in owned.rglob("*") if p.is_file()}
sources = [root / "rust/dashboard-rs/src" / name for name in ("dashboard.rs", "document.rs", "assets.rs", "port.rs")]
env = dict(os.environ, CARGO_INCREMENTAL="0", RUSTC_WORKSPACE_WRAPPER=str(wrapper),
           LLVM_PROFILE_FILE=str(scratch / "%p-%m.profraw"))
command = ["cargo", "test", "--manifest-path", "rust/dashboard-rs/Cargo.toml", "--locked", "--offline", "--message-format=json"]
started = time.monotonic()
peak = 0
process = None
log = state / "coverage.stdout"

def allocation():
    seen = set()
    size = 0
    for scope in (owned, scratch):
        for path in scope.rglob("*"):
            if path in before or not path.is_file():
                continue
            stat = path.stat()
            key = stat.st_dev, stat.st_ino
            if key not in seen:
                seen.add(key)
                size += stat.st_blocks * 512
    return size

try:
    with log.open("w") as out:
        process = subprocess.Popen(command, env=env, stdout=out, stderr=subprocess.STDOUT, start_new_session=True)
        while process.poll() is None:
            peak = max(peak, allocation())
            if peak > 100_000_000:
                os.killpg(process.pid, signal.SIGKILL)
            time.sleep(0.05)
    assert process.returncode == 0, log.read_text()[-6000:]
    binaries = []
    for line in log.read_text().splitlines():
        try:
            row = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(row, dict) and row.get("reason") == "compiler-artifact" and row.get("manifest_path") == str(root / "rust/dashboard-rs/Cargo.toml") and row.get("executable"):
            binaries.append(row["executable"])
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    llvm = sysroot / "lib/rustlib" / host / "bin"
    profile = scratch / "merged.profdata"
    subprocess.run([str(llvm / "llvm-profdata"), "merge", "-sparse", *map(str, scratch.glob("*.profraw")), "-o", str(profile)], check=True)
    export = [str(llvm / "llvm-cov"), "export", "-instr-profile=" + str(profile), binaries[0]]
    for binary in binaries[1:]:
        export.extend(["-object", binary])
    export.extend(map(str, sources))
    report = subprocess.check_output(export)
    data = json.loads(report)
    files = [f for group in data["data"] for f in group["files"] if Path(f["filename"]) in sources]
    assert {Path(f["filename"]) for f in files} == set(sources)
    totals = {}
    for metric in ("lines", "functions"):
        count = sum(f["summary"][metric]["count"] for f in files)
        covered = sum(f["summary"][metric]["covered"] for f in files)
        totals[metric] = dict(count=count, covered=covered, percent=100 * covered / count)
    (state / "coverage.json.gz").write_bytes(gzip.compress(report, mtime=0))
    shutil.copyfile(profile, state / "coverage.profdata")
    peak = max(peak, allocation())
    receipt = dict(seconds=time.monotonic()-started, command=command, export=export, totals=totals,
                   files={f["filename"]: f["summary"] for f in files}, transient_peak=peak,
                   source_sha256={str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest() for p in sources})
    (state / "coverage.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({k: receipt[k] for k in ("seconds", "totals", "transient_peak")}))
    assert all(m["percent"] >= 90 for m in totals.values())
finally:
    if process and process.poll() is None:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
    # Only this wrapper's newly created package outputs are disposable.
    removed = {}
    for path in owned.rglob("*"):
        if path.is_file() and path not in before:
            removed[str(path)] = path.stat().st_blocks * 512
            path.unlink()
    (state / "coverage-cleanup.json").write_text(json.dumps(dict(removed=removed, transient_peak=peak), indent=2) + "\n")
    shutil.rmtree(scratch)
