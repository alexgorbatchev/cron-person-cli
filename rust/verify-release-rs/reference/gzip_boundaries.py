"""Separate gzip wire inputs; every expected reply comes from the real Go process."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path


INPUTS = Path(__file__).resolve().parents[1] / "tests/gzip_boundaries.inputs.jsonl"
INPUT_SHA256 = "022c0e3ff2020ca08228dbf1cbb30212cbade27d92f980b6f6c0108a8d3e09cf"
WINDOW_INPUTS = INPUTS.with_name("gzip_window.inputs.jsonl")
WINDOW_INPUT_SHA256 = "a091c16d31d26a53d909fb118c8c6608f0b50ce8710d1ea22f7cb8e14b3cd135"
SOURCES = (
    "rust/verify-release-rs/src/gzip_diagnostic.rs",
    "rust/verify-release-rs/tests/gzip_diagnostic_contracts.rs",
    "rust/verify-release-rs/src/lib.rs",
    "rust/verify-release-rs/src/transport.rs",
    "rust/verify-release-rs/src/archive.rs",
)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cases():
    return input_cases(INPUTS, INPUT_SHA256)


def window_cases():
    return input_cases(WINDOW_INPUTS, WINDOW_INPUT_SHA256)


def input_cases(path, expected_sha256):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected_sha256:
        raise RuntimeError("gzip input bytes differ from the retained proposals")
    return [json.loads(line) for line in data.decode("utf-8").split("\n") if line]


def record(output, build, candidate, q, *, window=False):
    output.mkdir(parents=True, exist_ok=False)
    path = WINDOW_INPUTS if window else INPUTS
    corpus = window_cases() if window else cases()
    (output / "inputs.jsonl").write_bytes(path.read_bytes())
    provenance = {
        "go": build["receipt"], "candidate_sha256": sha(Path(candidate[0])),
        "generator_sha256": sha(Path(__file__)),
        "qualify_sha256": sha(Path(q["__file__"])), "inputs_sha256": sha(path),
        "source_sha256": {name: sha(q["ROOT"] / name) for name in SOURCES},
    }
    (output / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")
    environment = dict(build.get("environment", os.environ))
    for key in ("HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy",
                "ALL_PROXY", "all_proxy", "REQUEST_METHOD", "TZ", "SSL_CERT_FILE", "SSL_CERT_DIR"):
        environment.pop(key, None)
    environment["TZ"] = "UTC"
    outputs = []
    for label, command in (("original-1", [build["binary"]]),
                           ("original-2", [build["binary"]]), ("candidate", candidate)):
        observed = []
        for case in corpus:
            observed.extend(q["invoke"](command, [case], base_environment=environment,
                                         evidence=output / (label + "-" + case["id"])))
            (output / (label + ".jsonl")).write_text("".join(
                json.dumps(row, ensure_ascii=True, sort_keys=True) + "\n" for row in observed), encoding="utf-8")
        outputs.append(observed)
    summary = {
        "cases": len(corpus), "ordering_waivers": [],
        "unstable_originals": [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[1], strict=True) if a != b],
        "differences": [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[2], strict=True) if a != b],
    }
    (output / "diff.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    return summary
