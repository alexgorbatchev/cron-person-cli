"""Run one complete verifier fixture without deriving an expected reply."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import signal
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("sdk_verifier_native", ROOT / "rust/reference/verifier-qualification.py")
VERIFIER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VERIFIER)
REPLAY = VERIFIER.REPLAY


def canonical_observation(case, observation):
    """Keep the sole approved exact message multiset exception at transport level."""
    result = json.loads(json.dumps(observation))
    if case == REPLAY.unordered_fixture():
        if not REPLAY.equivalent(case, result, result):
            raise ValueError("missing-assets reply violates the exact approved message multiset")
        result["reply"]["error"] = "\n".join(sorted(result["reply"]["error"].split("\n")))
    return json.dumps(result, ensure_ascii=True, sort_keys=True, separators=(",", ":"))


def observe(case, kind):
    if not isinstance(case, dict) or not isinstance(case.get("id"), str) or not isinstance(case.get("input"), dict):
        raise ValueError("expected a complete named verifier input envelope")
    key = "VERIFIER_GO_REFERENCE" if kind == "go" else "VERIFIER_SDK_RUST_PROBE"
    binary = Path(os.environ[key]).resolve(strict=True)
    binary_hash = VERIFIER.digest(binary)
    if kind == "rust" and binary_hash != os.environ["VERIFIER_SDK_RUST_PROBE_SHA256"]:
        raise ValueError("native example bytes changed after Cargo artifact attribution")
    parent = Path(os.environ["VERIFIER_SDK_EVIDENCE"]).resolve(strict=True)
    # Keep raw evidence even on failure. Caller owns this whole invocation directory.
    evidence = Path(tempfile.mkdtemp(prefix=kind + "-", dir=parent))
    VERIFIER.write_json(evidence / "case.json", case)
    VERIFIER.write_json(evidence / "binary.json", {"path": str(binary), "sha256": binary_hash})
    rows = REPLAY.invoke([str(binary)], [case], evidence=evidence / "raw",
                         base_environment=dict(os.environ))
    if len(rows) != 1 or rows[0].get("id") != case["id"]:
        raise ValueError("fixture returned an incomplete or mismatched observation")
    VERIFIER.write_json(evidence / "observation.json", rows[0])
    if VERIFIER.digest(binary) != binary_hash:
        raise ValueError("native fixture executable changed during observation")
    canonical = canonical_observation(case, rows[0])
    (evidence / "canonical.json").write_text(canonical + "\n", encoding="utf-8")
    return canonical


def cancelled(signum, _frame):
    raise VERIFIER.Cancelled(f"verifier SDK fixture received signal {signum}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kind", choices=("go", "rust"), required=True)
    args = parser.parse_args()
    for name in ("SIGTERM", "SIGINT"):
        signal.signal(getattr(signal, name), cancelled)
    # Native process and all real servers unwind through the existing owner.
    sys.stdout.write(observe(json.load(sys.stdin), args.kind))
