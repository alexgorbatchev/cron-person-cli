"""Capture allocated inode baselines without attributing concurrent workers' outputs."""
import argparse
import json
import os
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("mode", choices=["baseline", "delta", "closure"])
parser.add_argument("--root", default=".cache/rust-source-attribution-target")
parser.add_argument("--baseline", default=".state/dashboard-native-4417-budget.json")
args = parser.parse_args()
root = Path(args.root)
files = {}
for directory, _, names in os.walk(root):
    for name in names:
        path = Path(directory, name)
        try:
            st = path.stat()
        except FileNotFoundError:
            continue
        files[str(path)] = [st.st_dev, st.st_ino, st.st_blocks * 512]
if args.mode == "baseline":
    Path(args.baseline).write_text(json.dumps(files))
    print(json.dumps({"files": len(files), "baseline": args.baseline}))
else:
    old = json.loads(Path(args.baseline).read_text())
    before = {(x[0], x[1]) for x in old.values()}
    if args.mode == "closure":
        directories = set()
        for log in Path(".state/dashboard-native-4417").glob("*.stdout"):
            for line in log.read_text(errors="replace").splitlines():
                try:
                    row = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if not isinstance(row, dict) or row.get("reason") != "compiler-artifact":
                    continue
                for name in row.get("filenames", []):
                    path = Path(name).resolve()
                    if path.parent.name == "out":
                        directories.add(path.parent.parent)
        for profile in ("debug", "release"):
            unit = root / profile / "build/dashboard-rs"
            if unit.exists():
                directories.update(p.resolve() for p in unit.iterdir() if p.is_dir())
            incremental = root / profile / "incremental"
            if incremental.exists():
                result = subprocess.run(["rg", "-l", "-a", "--null", "dashboard_rs|dashboard-rs", str(incremental)], capture_output=True, check=False)
                assert result.returncode in (0,1), result.stderr
                for match in result.stdout.decode().split("\0"):
                    if not match: continue
                    path = Path(match).relative_to(incremental)
                    if path.parts[0].startswith(("dashboard_rs-", "native-", "server-", "replay-")):
                        directories.add((incremental/path.parts[0]).resolve())
        prefixes = tuple(str(d) + os.sep for d in directories)
        files = {p: v for p, v in files.items() if str(Path(p).resolve()).startswith(prefixes)}
    changed = {p: v for p, v in files.items() if tuple(v[:2]) not in before}
    seen = set()
    total = 0
    for value in changed.values():
        identity = tuple(value[:2])
        if identity not in seen:
            total += value[2]
            seen.add(identity)
    receipt={"all_new_allocated_bytes": total, "new_files": len(changed),
             "limitation": "Includes concurrent work" if args.mode == "delta" else "Actual Cargo artifact hash directories plus unit variants; pre-existing inodes excluded"}
    if args.mode == "closure":
        Path(".state/dashboard-native-4417/closure.json").write_text(json.dumps({**receipt,"files":changed},indent=2)+"\n")
    print(json.dumps(receipt))
