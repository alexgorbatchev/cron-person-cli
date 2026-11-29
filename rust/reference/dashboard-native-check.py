"""Run one checked command and retain exact wall-time and streams."""
import argparse
import json
import subprocess
import time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("name")
parser.add_argument("command", nargs=argparse.REMAINDER)
args = parser.parse_args()
directory = Path(".state/dashboard-native-4417")
directory.mkdir(exist_ok=True)
start = time.monotonic()
with (directory / f"{args.name}.stdout").open("wb") as out, (directory / f"{args.name}.stderr").open("wb") as err:
    result = subprocess.run(args.command, stdout=out, stderr=err, check=False)
receipt = {"command": args.command, "exit": result.returncode, "seconds": time.monotonic() - start}
(directory / f"{args.name}.json").write_text(json.dumps(receipt, indent=2) + "\n")
print(json.dumps(receipt))
if result.returncode:
    print((directory / f"{args.name}.stderr").read_text(errors="replace")[-6000:])
raise SystemExit(result.returncode)
