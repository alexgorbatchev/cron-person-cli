"""Separate YAML input extension. Expected replies must come from actual Go."""
from __future__ import annotations

import base64
import hashlib
import json
from pathlib import Path


INPUTS = Path(__file__).resolve().parents[1] / "tests/yaml_boundaries.inputs.jsonl"
REVIEW_INPUTS = INPUTS.with_name("yaml_review_boundaries.inputs.jsonl")
REVIEW_INPUT_SHA256 = "301d2763d3491c782bc0023b6750a0d09b5bc318aba37a51140bd334d18c7313"
NUMERIC_INPUTS = INPUTS.with_name("yaml_numeric_review.inputs.jsonl")
NUMERIC_INPUT_SHA256 = "c2da34b49b38827c60592874bb8a1f7b7a762bba1236dd468a00d4a080000e1c"


def generate_cases():
    result = []
    def add(name, data):
        if isinstance(data, str):
            data = data.encode("utf-8")
        result.append({"id": "yaml-extension-" + name,
                       "input": {"op": "config", "data": base64.b64encode(data).decode("ascii")}})
    suffix = "\nbuilds: [{binary: demo}]\n"
    for index, value in enumerate([
        "!!null null", "!!null bad", "!!bool TRUE", "!!bool yes", "!!int 0x10", "!!int .1",
        "!!float 42", "!!float 18446744073709551615", "!!float +9223372036854775808",
        "!!float .1_2", "!!float .1__2", "!!float ._12", "!!float 1__2", "!!float 0b+1",
        "!!int 0x+1", "!!int 0b-1", "!!int -0b+1", "!!int 0o+7", "!!int -0o-7",
        "!!int 0X10", "!!int 0b1111111111111111111111111111111111111111111111111111111111111111",
        "!!int 18446744073709551616", "!!float 1e999", "!!float .1e999", "!!float 1e-999",
        "!!timestamp 2026-1-2", "!!timestamp 2026-1-2T1:2:3Z", "!!timestamp 2026-2-29",
        "!!timestamp 2026-1-2T1:2:3+24:60", "!!timestamp 2026-1-2 1:2:3Z",
        "!custom null", "!custom true", "! true", "! 'null'", "'<<'", "!!merge '<<'",
        "!!binary /w==", "!!binary /x==", "!!binary Zg", "!!binary Zg==", "!!binary bad!",
        '!!binary "Zg==\\n"', '!!binary "Zg== "', '!!binary "Zg==\\r\\n"',
    ]):
        add(f"scalar-{index}", "project_name: " + value + suffix)
    for name, text in [
        ("first-document", "project_name: p\nbuilds: [{}]\n---\n[unterminated"),
        ("empty-document", "---\n...\nproject_name: p"),
        ("yaml-11", "%YAML 1.1\n---\nproject_name: p\nbuilds: [{}]\n"),
        ("yaml-12", "%YAML 1.2\n---\nproject_name: p\nbuilds: [{}]\n"),
        ("yaml-12-second-line", "\n%YAML 1.2\n---\nproject_name: p\nbuilds: [{}]\n"),
        ("tags", "%TAG !e! tag:yaml.org,2002:\n---\nproject_name: !e!str null\nbuilds: [{}]\n"),
        ("reused-anchor", "a: &a first\nb: &a second\nproject_name: *a\nbuilds: [{}]\n"),
        ("unknown-alias", "unknown: *missing\nproject_name: p\nbuilds: [{}]\n"),
        ("ignored-cycle", "unknown: &a [*a]\nproject_name: p\nbuilds: [{}]\n"),
        ("visited-cycle", "project_name: p\nbuilds: [&a {<<: *a}]\n"),
        ("merge-order", "a: &a {project_name: a}\nb: &b {project_name: b}\n<<: [*a,*b]\nbuilds: [{}]\n"),
        ("null-overrides-merge", "a: &a {project_name: a}\n<<: *a\nproject_name: null\nbuilds: [{}]\n"),
        ("invalid-merge-scalar", "project_name: p\nbuilds: [{<<: 1}]\n"),
        ("invalid-merge-sequence", "project_name: p\nbuilds: [{<<: [{}, 1]}]\n"),
        ("quoted-merge", "project_name: p\n'<<': {project_name: other}\nbuilds: [{}]\n"),
        ("alias-key-duplicate", "a: &a project_name\nproject_name: first\n*a: second\nbuilds: [{}]\n"),
        ("binary-key-duplicate", "project_name: first\n!!binary cHJvamVjdF9uYW1l: second\nbuilds: [{}]\n"),
        ("quoted-plain-duplicate", "project_name: first\n'project_name': second\nbuilds: [{}]\n"),
        ("unknown-nested-duplicate", "unknown: {x: 1,x: 2}\nproject_name: p\nbuilds: [{}]\n"),
        ("long-multibyte-type-error", "project_name: p\nbuilds: ['éééééé']\n"),
        ("null-build-elements", "project_name: p\nbuilds: [null, {}]\n"),
        ("null-tag-root-map", "!!null {project_name: p, builds: [{}]}\n"),
        ("null-tag-root-sequence", "!!null [project_name, p]\n"),
        ("null-tag-project-map", "project_name: !!null {x: y}\nbuilds: [{}]\n"),
        ("null-tag-build-map", "project_name: p\nbuilds: [!!null {binary: ignored}, {}]\n"),
        ("null-tag-builds-map", "project_name: p\nbuilds: !!null {binary: ignored}\n"),
        ("null-tag-platform-map", "project_name: p\nbuilds: [{goos: !!null {x: y}}]\n"),
        ("null-array-elements", "project_name: p\nbuilds: [{goos: [null, true, 01]}]\n"),
        ("scalar-sequence", "project_name: p\nbuilds: [{binary: [1,2]}]\n"),
        ("scalar-map", "project_name: p\nbuilds: [{binary: {x: 1}}]\n"),
        ("syntax-flow", "project_name: p\nbuilds: ["),
        ("syntax-indent", "project_name: p\nbuilds:\n - binary: a\n  goos: b\n"),
        ("syntax-quote", 'project_name: "unterminated'),
        ("syntax-escape", 'project_name: "\\q"'),
        ("syntax-directive", "%INVALID\n---\nx: y\n"),
        ("syntax-unclosed-tag", "project_name: !<tag:broken value\n"),
    ]:
        add(name, text)
    valid = "project_name: p\nbuilds: [{}]\n"
    for encoding, bom in [("utf-8", b"\xef\xbb\xbf"), ("utf-16-le", b"\xff\xfe"), ("utf-16-be", b"\xfe\xff")]:
        add(encoding, bom + valid.encode(encoding))
    for name, data in [
        ("nul", b"project_name: p\x00"), ("utf8-leading", b"\xff"),
        ("utf8-trailing", b"\xc2x"), ("utf8-incomplete", b"\xe2\x82"),
        ("utf8-overlong", b"\xc0\x80"), ("utf8-surrogate", b"\xed\xa0\x80"),
        ("utf8-range", b"\xf4\x90\x80\x80"), ("utf16-odd", b"\xff\xfea"),
        ("utf16-low", b"\xff\xfe\x00\xdc"), ("utf16-high", b"\xff\xfe\x00\xd8"),
        ("utf16-not-low", b"\xff\xfe\x00\xd8a\x00"),
    ]:
        add(name, data)
    return result


def cases():
    return [json.loads(line) for line in INPUTS.read_text(encoding="utf-8").split("\n") if line]


def review_cases():
    data = REVIEW_INPUTS.read_bytes()
    if hashlib.sha256(data).hexdigest() != REVIEW_INPUT_SHA256:
        raise RuntimeError("YAML review input bytes differ from the retained proposals")
    return [json.loads(line) for line in data.decode("utf-8").split("\n") if line]


def numeric_cases():
    data = NUMERIC_INPUTS.read_bytes()
    if hashlib.sha256(data).hexdigest() != NUMERIC_INPUT_SHA256:
        raise RuntimeError("YAML numeric input bytes differ from the retained probes")
    return [json.loads(line) for line in data.decode("utf-8").split("\n") if line]


def record(output, build, candidate, q, *, review=False, numeric=False):
    if review and numeric:
        raise ValueError("select one independent YAML cohort")
    output.mkdir(parents=True, exist_ok=False)
    path = NUMERIC_INPUTS if numeric else REVIEW_INPUTS if review else INPUTS
    corpus = numeric_cases() if numeric else review_cases() if review else cases()
    def write(name, rows):
        (output / name).write_text("".join(json.dumps(row, ensure_ascii=True, sort_keys=True,
                                                   separators=(",", ":")) + "\n" for row in rows), encoding="utf-8")
    if review or numeric:
        (output / "inputs.jsonl").write_bytes(path.read_bytes())
    else:
        write("inputs.jsonl", corpus)
    provenance = {"go": build["receipt"], "generator_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  "inputs_sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    if review or numeric:
        provenance.update(candidate_sha256=hashlib.sha256(Path(candidate[0]).read_bytes()).hexdigest(),
                          qualify_sha256=hashlib.sha256(Path(q["__file__"]).read_bytes()).hexdigest())
    (output / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")
    outputs = []
    for label, command in [("original-1", [build["binary"]]), ("original-2", [build["binary"]]), ("candidate", candidate)]:
        outputs.append(q["invoke"](command, corpus, base_environment=build.get("environment"), evidence=output / (label + "-transport")))
        write(label + ".jsonl", outputs[-1])
    summary = {"cases": len(corpus), "differences": [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[2], strict=True) if a != b],
               "unstable_originals": [case["id"] for case, a, b in zip(corpus, outputs[0], outputs[1], strict=True) if a != b], "ordering_waivers": []}
    (output / "diff.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    return summary
