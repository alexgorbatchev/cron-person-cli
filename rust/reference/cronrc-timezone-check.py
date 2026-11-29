"""Execute original Go and native Rust timezone loaders in isolated processes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--rust-probe", required=True, type=Path)
    parser.add_argument("--check-recording", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    started = time.monotonic()
    scratch = Path(tempfile.mkdtemp(prefix="cronrc-timezone-", dir=ROOT / ".tmp"))
    rows = []
    try:
        source = scratch / "main.go"
        source.write_bytes((ROOT / "rust/reference/cronrc-timezone.go.txt").read_bytes())
        original = scratch / "original"
        go_tmp = scratch / "go-tmp"
        go_tmp.mkdir()
        subprocess.run(["go", "build", "-o", str(original), str(source)], cwd=ROOT, check=True,
                       env=os.environ | {"GOTMPDIR": str(go_tmp), "GOTOOLCHAIN": "local",
                                         "GOPROXY": "off", "GOSUMDB": "off"}, timeout=60)
        zones = scratch / "zones"
        (zones / "Fixture").mkdir(parents=True)
        tzif = b"TZif\0" + bytes(15) + struct.pack(">6I", 0, 0, 0, 0, 1, 4) + bytes(6) + b"UTC\0"
        (zones / "Fixture/Valid").write_bytes(tzif)
        (zones / "Fixture/Broken").write_bytes(b"TZif\0truncated")
        empty = scratch / "empty"
        empty.mkdir()
        archive = scratch / "stored.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_STORED) as output:
            output.writestr("Fixture/Valid", tzif)
        corrupt = scratch / "corrupt.zip"
        corrupt.write_bytes(b"corrupt archive")
        modes = {"bundled": "", "directory": str(zones), "empty": str(empty),
                 "missing": str(scratch / "missing"), "stored-zip": str(archive),
                 "corrupt-zip": str(corrupt)}
        names = ["", "UTC", "Local", "../UTC", "/UTC", "America/New_York",
                 "Invalid/CronPersonMissing", "Fixture/Valid", "Fixture/Broken"]
        schedules = [prefix + name + " 0 * * *" for prefix in ["TZ=", "CRON_TZ="] for name in names]
        schedules += ["TZ=Fixture/Valid bad * * 7", "TZ=Fixture/Valid 0 * * 5-7/2",
                      "TZ=Fixture/Valid 0 * * * *", "TZ=Fixture/Valid 0 * *",
                      "tz=Fixture/Valid 0 * * *"]
        payload = "".join(json.dumps(value) + "\n" for value in schedules)
        for mode, zoneinfo in modes.items():
            env = os.environ | {"ZONEINFO": zoneinfo, "TZ": ":/nonexistent/cronrc-timezone-fixture"}
            outputs = []
            for binary in [original, args.rust_probe.resolve()]:
                completed = subprocess.run([str(binary)], input=payload, text=True, capture_output=True,
                                           env=env, cwd=ROOT, timeout=15, check=True)
                values = [json.loads(line) for line in completed.stdout.splitlines()]
                assert len(values) == len(schedules), completed
                outputs.append(values)
            for schedule, go, rust in zip(schedules, *outputs, strict=True):
                accepted = go != rust
                if accepted:
                    assert schedule.split()[0].startswith(("TZ=", "CRON_TZ=")), (mode, schedule)
                    assert "provided bad location" in go.get("error", "") or "provided bad location" in rust.get("error", ""), (mode, schedule, go, rust)
                rows.append({"environment": mode, "zoneinfo": zoneinfo, "schedule": schedule,
                             "original": go, "actual": rust, "approved_timezone_difference": accepted})
        (args.output / "observations.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
        normalized = json.loads(json.dumps(rows).replace(str(scratch), "$FIXTURE"))
        if args.check_recording:
            recorded = [json.loads(line) for line in args.check_recording.read_text().splitlines()]
            assert normalized == recorded, "timezone observations differ from the checked host recording"
        (args.output / "normalized-observations.jsonl").write_text("".join(json.dumps(row) + "\n" for row in normalized))
        summary = {"calls": len(rows), "exact": sum(not row["approved_timezone_difference"] for row in rows),
                   "approved_timezone_differences": sum(row["approved_timezone_difference"] for row in rows),
                   "seconds": time.monotonic() - started,
                   "fixture_tzif_sha256": hashlib.sha256(tzif).hexdigest(),
                   "go_source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
                   "rust_probe_sha256": hashlib.sha256(args.rust_probe.read_bytes()).hexdigest(),
                   "scope": "Actual Go versus Rust; six isolated ZONEINFO environments; differences authorized by the timezone-library decision."}
        (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(json.dumps(summary))
    finally:
        shutil.rmtree(scratch)
        (args.output / "cleanup.json").write_text(json.dumps({"removed_owned_scratch": str(scratch), "remaining": scratch.exists()}) + "\n")


if __name__ == "__main__":
    main()
