#!/usr/bin/env python3
"""Fresh, data-only Go observations and strict native-verifier replay.

No verification implementation lives here. Fixture generation, transport and
owned path/loopback-address normalization are the only adapter operations.
Original multi-error replies are retained in full, including unstable ordering.
"""
from __future__ import annotations

import argparse
import base64
import contextlib
from collections import Counter
import copy
import gzip
import functools
import hashlib
import http.server
import io
import importlib.util
import json
import os
import platform
from pathlib import Path
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import zipfile
import queue
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[3]
CRATE = Path(__file__).resolve().parents[1]
NATIVE_SPEC = importlib.util.spec_from_file_location("verifier_native_ci", ROOT / "rust/reference/native-ci.py")
NATIVE = importlib.util.module_from_spec(NATIVE_SPEC)
NATIVE_SPEC.loader.exec_module(NATIVE)
HISTORY_SPEC = importlib.util.spec_from_file_location("verifier_reference_history_build", ROOT / "rust/reference/history-build.py")
HISTORY = importlib.util.module_from_spec(HISTORY_SPEC)
HISTORY_SPEC.loader.exec_module(HISTORY)
VERSION = "1.2.3+build.1"
PREFIX = b"\0cron-person-native-build-v1\0"
SUFFIX = b"\0end-cron-person-native-build\0"
TARGETS = {
    ("linux", "amd64"): "x86_64-unknown-linux-gnu",
    ("linux", "arm64"): "aarch64-unknown-linux-musl",
    ("darwin", "amd64"): "x86_64-apple-darwin",
    ("darwin", "arm64"): "aarch64-apple-darwin",
    ("windows", "amd64"): "x86_64-pc-windows-msvc",
    ("windows", "arm64"): "aarch64-pc-windows-msvc",
}


def encoded(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def native(os_name: str, arch: str) -> bytes:
    if os_name == "linux":
        data = bytearray(128)
        data[:7] = b"\x7fELF\x02\x01\x01"
        struct.pack_into("<HHIQQ", data, 16, 2, 62 if arch == "amd64" else 183,
                         1, 0x400078, 64)
        struct.pack_into("<HHH", data, 52, 64, 56, 1)
        struct.pack_into("<IIQQQQQ", data, 64, 1, 5, 0, 0x400000, 0, 128, 128)
    elif os_name == "darwin":
        data = bytearray(56)
        struct.pack_into("<IIIIIIII", data, 0, 0xFEEDFACF,
                         0x1000007 if arch == "amd64" else 0x100000C,
                         0, 2, 1, 24, 0, 0)
        struct.pack_into("<III", data, 32, 0x32, 24, 1)
    else:
        data = bytearray(392)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 60, 128)
        data[128:132] = b"PE\0\0"
        struct.pack_into("<H", data, 132, 0x8664 if arch == "amd64" else 0xAA64)
        struct.pack_into("<HHH", data, 148, 240, 2, 0x20B)
        struct.pack_into("<H", data, 220, 3)
        struct.pack_into("<I", data, 260, 16)
    return bytes(data) + PREFIX + VERSION.encode() + b"\0" + TARGETS[os_name, arch].encode() + SUFFIX


def archive(entries: list[tuple[str, bytes]], *, zipped: bool) -> bytes:
    output = io.BytesIO()
    if zipped:
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as writer:
            for name, data in entries:
                info = zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                writer.writestr(info, data)
        return output.getvalue()
    with tarfile.open(fileobj=output, mode="w") as writer:
        for name, data in entries:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = 0o700
            writer.addfile(info, io.BytesIO(data))
    return gzip.compress(output.getvalue(), mtime=0)


def uvarint(value: int) -> bytes:
    output = bytearray()
    while value > 127:
        output.append((value & 127) | 128)
        value >>= 7
    output.append(value)
    return bytes(output)


def go_image(kind="elf", *, module=None, width=8, pointer=False, little=True) -> bytes:
    """Generate object-format inputs, never expected verifier observations."""
    if module is None:
        module = f'path\tfixture\nbuild\tGOOS=linux\nbuild\tGOARCH=amd64\nbuild\t-ldflags="-X main.version={VERSION}"\n'.encode()
    framed = bytes.fromhex("3077af0c9274080241e1c107e6d618e6") + module + bytes.fromhex("f932433186182072008242104116d8f2")
    version = b"go1.26.11"
    blob = bytearray(32)
    blob[:14] = b"\xff Go buildinf:"
    blob[14] = width
    blob[15] = (0 if little else 1) if pointer else 2
    address = 0x400100 if kind == "elf" else 32 if kind == "plan9" else 0x140001000 if kind == "pe" else 0x100000100
    if pointer:
        order = "little" if little else "big"
        blob.extend(bytes(96))
        version_at, module_at = 128, 128 + len(version)
        blob.extend(version + framed)
        for slot, at, content in [(16, 64, version), (16+width, 80, framed)]:
            blob[slot:slot+width] = (address + at).to_bytes(width, order)
            content_at = version_at if at == 64 else module_at
            blob[at:at+width] = (address + content_at).to_bytes(width, order)
            blob[at+width:at+2*width] = len(content).to_bytes(width, order)
    else:
        blob.extend(uvarint(len(version)) + version + uvarint(len(framed)) + framed)
    if kind == "elf":
        data = bytearray(native("linux", "amd64")[:128])
        data.extend(bytes(128))
        struct.pack_into("<IIQQQQQ", data, 64, 1, 6, 256, address, address, len(blob), len(blob))
    elif kind == "plan9":
        data = bytearray(32)
        struct.pack_into(">III", data, 0, 0x1EB, 0, len(blob))
    elif kind == "pe":
        data = bytearray(native("windows", "amd64")[:392])
        data.extend(bytes(120))
        struct.pack_into("<H", data, 134, 1)
        struct.pack_into("<Q", data, 176, 0x140000000)
        data[392:400] = b".data\0\0\0"
        struct.pack_into("<IIII", data, 400, len(blob), 0x1000, len(blob), 512)
        struct.pack_into("<I", data, 428, 0xC0000040)
    elif kind == "macho":
        data = bytearray(256)
        struct.pack_into("<IIIIIIII", data, 0, 0xFEEDFACF, 0x1000007, 0, 2, 1, 72, 0, 0)
        struct.pack_into("<II", data, 32, 0x19, 72)
        data[40:56] = b"__DATA" + bytes(10)
        struct.pack_into("<QQQQIIII", data, 56, address, len(blob), 256, len(blob), 3, 3, 0, 0)
    else:
        raise ValueError(kind)
    return bytes(data) + bytes(blob)


def cases() -> list[dict]:
    result = []

    def add(case_id: str, op: str, **values):
        result.append({"id": case_id, "input": {"op": op, **values}})

    for index, flags in enumerate([
        "", "-X main.version=1.2.3", "-X=main.version=1.2.3", "-Xmain.version=1.2.3",
        "-X main.version=1 -X=main.version=2", "-X main.version=", "-X", "-X -X=main.version=2",
        "-s -w -X other.version=3", '-X "main.version=1.2.3"',
        *[f"-X{space}main.version=1.2.3" for space in ["\t", "\r\n", "\u0085", "\u00a0", "\u2007", "\u2028", "\u3000"]],
    ]):
        add(f"flags-{index:02}", "injected", text=flags)
    for index, raw in enumerate([b"", b"hello", b'"\\\n\r\t\a\b\v\f\x00\x1f\x7f',
                                 bytes(range(256)), "\u0085\u00a0\u00ad\u2000\u200b\u2028\ue000\U0001f680".encode(), "\U0001cc00".encode()]):
        add(f"quote-{index}", "quote", data=encoded(raw))
    for index, text in enumerate([
        "", "abc  file\n", "abc  file\r\n", "  \n", "abc file\n", "abc  a  b\n",
        "one  file\ntwo  file\n", "abc  file", "\n", "a  file\r", "a  f\nbad\nc  g\n",
        "x" * 65530 + "  f\n", "x" * 65536 + "  f\n",
    ]):
        add(f"checksums-{index:02}", "checksums", text=text)
    for index, text in enumerate([
        "", "null", "[]", "project_name: demo\nbuilds: [{}]\n", "project_name: demo\nbuilds: []\n",
        "project_name: demo\nbuilds: [{}, {}]\n", "project_name: ''\nbuilds: [{}]\n",
        "project_name: 123\nbuilds: [{binary: true, goos: [linux], goarch: [amd64]}]\n",
        "project_name: demo\nproject_name: duplicate\nbuilds: [{}]\n",
        "project_name: demo\nbuilds: [{}]\nunknown: ignored\n",
        "project_name: [demo]\nbuilds: [{}]\n", "project_name: demo\nbuilds: [\n",
        "project_name: demo\nbuilds: [{}]\n---\nproject_name: ignored\n",
        "project_name: &name demo\nbuilds: [{binary: *name}]\n",
    ]):
        add(f"config-{index:02}", "config", text=text)
    for index, text in enumerate([
        "", "path\tdemo\n", "build\tGOOS=linux\nbuild\tGOARCH=amd64\n",
        'build\t-ldflags="-X main.version=1.2.3"\n', "build\tGOOS=linux\nbuild\tGOOS=windows\n",
        "build\tx=unfinished", "build\t\n", "build\t=value\n", "build\tkey\n", 'build\t"key"\n',
        'build\t"key"!value\n', "build\tbad key=value\n", "build\tkey=bad value\n",
        'build\tkey="\\q"\n', "mod\tdemo\n", "dep\ta\tb\tc\td\n", "=>\ta\tb\tc\n",
        "mod\ta\tb\n=>\tx\ty\tz\n", 'build\t`k\r`=`v\r`\n', 'build\t""=""\n',
        'build\tkey="\\xff"\n', 'build\tkey="\\uD800"\n', 'build\tkey="\\400"\n',
    ]):
        add(f"module-{index:02}", "module", text=text)
    for index, raw in enumerate([
        b'build\tkey="\\xff\\377\\u00ff"\n', b'build\t"\\xff"="value"\n',
        b'build\tkey=\xff\n', b'build\tkey="\xff"\n', b'build\t"key"\tvalue\n',
    ]):
        add(f"module-raw-{index}", "module-raw", raw_text=encoded(raw))
    for index, tag in enumerate([b"v1.2.3-\xff", b"--help", b"", b"--"]):
        add(f"argv-raw-{index}", "run-raw", raw_text=encoded(tag))
    raw_tag = b"v1.2.3-\xff a+"
    result.append({"id": "workflow-raw-tag", "input": {"op": "workflow-raw", "raw_text": encoded(raw_tag)},
                   "routes": {"/repos/alexgorbatchev/cron-person-cli/actions/workflows/release.yml/runs?branch=v1.2.3-%FF+a%2B": {"json": {"workflow_runs": []}}}})
    if os.name != "nt":
        add("path-raw-missing", "path-raw", raw_path=encoded(b"missing-\xff"), version=VERSION, os="linux", arch="amd64")
        add("binary-raw-go-setting", "binary-raw", raw_path=encoded(b"binary-\xff"), data=encoded(go_image(module=b"build\tGOOS=\xff\nbuild\tGOARCH=amd64\n")), version=VERSION, os="linux", arch="amd64")
    for kind in ["elf", "pe", "macho", "plan9"]:
        add("legacy-inline-" + kind, "binary", data=encoded(go_image(kind)), version=VERSION, os="linux", arch="amd64")
    for width in [4, 8]:
        for little in [False, True]:
            add(f"legacy-pointer-{width}-{little}", "binary", data=encoded(go_image(width=width, pointer=True, little=little)), version=VERSION, os="linux", arch="amd64")
    for name, settings in [
        ("wrong-os", b"build\tGOOS=darwin\nbuild\tGOARCH=amd64\n"),
        ("wrong-version", b"build\tGOOS=linux\nbuild\tGOARCH=amd64\nbuild\t-ldflags=-X=main.version=9.9.9\n"),
        ("malformed-module", b"mod\tone-column\n"),
        ("missing-settings", b"path\tfixture\n"),
    ]:
        add("legacy-" + name, "binary", data=encoded(go_image(module=settings)), version=VERSION, os="linux", arch="amd64")
    go = go_image()
    for name, broken in [("header", go.replace(b"\xff Go buildinf:", b"\xfe Go buildinf:")), ("empty-version", go[:288] + b"\0" + go[289:])]:
        add("legacy-corrupt-" + name, "binary", data=encoded(broken + native("linux", "amd64")), version=VERSION, os="linux", arch="amd64")
    for (os_name, arch), triple in TARGETS.items():
        data = native(os_name, arch)
        for op in ["native", "binary"]:
            add(f"{op}-{os_name}-{arch}", op, data=encoded(data), version=VERSION, os=os_name, arch=arch)
        add(f"wrong-version-{os_name}-{arch}", "native", data=encoded(data), version="9.9.9", os=os_name, arch=arch)
        add(f"wrong-arch-{os_name}-{arch}", "native", data=encoded(data), version=VERSION, os=os_name, arch="arm64" if arch == "amd64" else "amd64")
        add(f"identity-{os_name}-{arch}", "identity", data=encoded(data), version=VERSION, text=triple)
    data = native("linux", "amd64")
    for name, broken in [
        ("none", b""), ("duplicate", data + PREFIX), ("no-terminator", data[:-len(SUFFIX)]),
        ("duplicate-terminator", data + SUFFIX), ("early-terminator", SUFFIX + data[:-len(SUFFIX)]),
        ("oversized", PREFIX + b"a" * 513 + SUFFIX), ("non-ascii", PREFIX + b"\xff" + SUFFIX),
        ("extra-field", data.replace(SUFFIX, b"\0extra" + SUFFIX)),
    ]:
        add("identity-" + name, "identity", data=encoded(broken), version=VERSION, text=TARGETS["linux", "amd64"])
    for index, version in enumerate(["", "1.2", "01.2.3", "1.2.3-01", "1.2.3-rc.01", "1.2.3+001", "1.2.3-rc.1+git", "1.2.3+", "1.2.3-", "1.2.3-☃", "1.2.3+" + "a" * 128]):
        add(f"semantic-version-{index}", "identity", data=encoded(data), version=version, text=TARGETS["linux", "amd64"])
    mutations = [
        ("elf-class", "linux", 4, b"\1"), ("elf-endian", "linux", 5, b"\2"),
        ("elf-osabi", "linux", 7, b"\11"), ("elf-relocatable", "linux", 16, b"\1\0"),
        ("elf-machine", "linux", 18, b"\50\0"), ("elf-header-size", "linux", 52, b"\77\0"),
        ("elf-no-program", "linux", 56, b"\0\0"), ("elf-program-size", "linux", 54, b"\67\0"),
        ("pe-dll", "windows", 150, b"\2\40"), ("pe-non-executable", "windows", 150, b"\0\0"),
        ("pe-32-bit", "windows", 152, b"\13\1"), ("pe-machine", "windows", 132, b"\304\1"),
        ("macho-dylib", "darwin", 12, b"\6\0\0\0"), ("macho-machine", "darwin", 4, b"\14\0\0\0"),
        ("macho-ios", "darwin", 40, b"\2\0\0\0"), ("macho-no-platform", "darwin", 32, b"\143\0\0\0"),
        ("macho-short-build", "darwin", 36, b"\20\0\0\0"), ("macho-command-size", "darwin", 20, b"\31\0\0\0"),
    ]
    for name, os_name, at, replacement in mutations:
        broken = bytearray(native(os_name, "amd64"))
        broken[at:at+len(replacement)] = replacement
        add(name, "native", data=encoded(broken), version=VERSION, os=os_name, arch="amd64")
    for os_name, size in [("linux", 30), ("windows", 64), ("darwin", 20)]:
        add(f"truncated-{os_name}", "native", data=encoded(native(os_name, "amd64")[:size]), version=VERSION, os=os_name, arch="amd64")
    for program in [2, 3]:
        broken = bytearray(native("linux", "arm64"))
        struct.pack_into("<I", broken, 64, program)
        add(f"arm-dynamic-{program}", "native", data=encoded(broken), version=VERSION, os="linux", arch="arm64")
    add("unsupported-target", "native", data=encoded(data), version=VERSION, os="freebsd", arch="amd64")
    for zipped in [False, True]:
        suffix = "zip" if zipped else "tar.gz"
        for name, entries in [
            ("selected", [("ignored", b"other"), ("cron-person", b"selected\0\xff")]),
            ("duplicate-first", [("cron-person", b"first"), ("cron-person", b"second")]),
            ("missing", [("directory/cron-person", b"nested")]), ("empty", []),
        ]:
            add(f"archive-{suffix}-{name}", "extract", name="fixture." + suffix, binary="cron-person", data=encoded(archive(entries, zipped=zipped)))
        for index, raw in enumerate([b"", b"not an archive", b"\x1f\x8b", b"PK\3\4"]):
            add(f"archive-{suffix}-broken-{index}", "extract", name="fixture." + suffix, binary="cron-person", data=encoded(raw))
    raw_tar = gzip.decompress(archive([("ignored", b"other"), ("cron-person", b"selected\0\xff")], zipped=False))
    multistream = gzip.compress(raw_tar[:600], mtime=0) + gzip.compress(raw_tar[600:], mtime=0)
    add("archive-multistream-selected", "extract", name="fixture.tar.gz", binary="cron-person", data=encoded(multistream))
    for args in [[], ["a", "b"], ["--", "tag"]]:
        add("usage-" + str(len(result)), "run", args=args)
    # Preserve the complete recorded 235-case prefix. New regressions append;
    # old actual observations are never replaced by generated expectations.
    return result + http_cases() + asset_cases() + compatibility_cases() + workflow_pagination_cases()


def workflow_pagination_cases() -> list[dict]:
    case = next(case for case in http_cases() if case["id"] == "workflow-success")
    jobs_path = "/repos/alexgorbatchev/cron-person-cli/actions/runs/42/jobs"
    jobs = case["routes"][jobs_path]["json"]["jobs"]
    case["id"] = "workflow-paginated-jobs"
    case["routes"][jobs_path]["json"] = {"total_count": 32, "jobs": [
        {"name": f"check {index}"} for index in range(30)
    ]}
    second_page = jobs_path + "?page=2"
    cases = []
    for suffix, response in [
        ("", {"json": {"total_count": 32, "jobs": jobs}}),
        ("-empty-page", {"json": {"total_count": 32, "jobs": []}}),
        ("-unavailable-page", {"status": 503, "body": encoded(b"not available")}),
    ]:
        fixture = copy.deepcopy(case)
        fixture["id"] += suffix
        fixture["routes"][second_page] = response
        cases.append(fixture)
    return cases


def http_cases() -> list[dict]:
    output = []
    tag = "v" + VERSION
    runs_path = "/repos/alexgorbatchev/cron-person-cli/actions/workflows/release.yml/runs?branch=" + tag.replace("+", "%2B")
    jobs_path = "/repos/alexgorbatchev/cron-person-cli/actions/runs/42/jobs"
    run = {"id": 42, "head_branch": tag, "event": "push", "conclusion": "success"}
    jobs = [
        {"name": "verify", "conclusion": "success", "started_at": "2026-01-01T00:00:00Z", "completed_at": "2026-01-01T00:01:00Z"},
        {"name": "release", "conclusion": "success", "started_at": "2026-01-01T00:01:00Z", "completed_at": "2026-01-01T00:02:00Z"},
    ]

    def add(name, run_data=None, job_data=None, status=200, body=None):
        routes = {runs_path: {"json": {"workflow_runs": [run] if run_data is None else run_data}, "status": status},
                  jobs_path: {"json": {"jobs": jobs if job_data is None else job_data}}}
        if body is not None:
            routes[runs_path] = {"body": encoded(body), "status": status}
        output.append({"id": "workflow-" + name, "input": {"op": "workflow", "text": tag, "token": "fixture-token"}, "routes": routes})

    add("success")
    add("no-run", [])
    add("wrong-event", [{**run, "event": "workflow_dispatch"}])
    add("wrong-branch", [{**run, "head_branch": "other"}])
    add("first-match", [{**run, "id": 10, "conclusion": "failure"}, run])
    for conclusion in ["failure", "", "cancelled", "x\n☃"]:
        add("conclusion-" + str(len(output)), [{**run, "conclusion": conclusion}])
    add("missing-job", job_data=jobs[:1])
    add("duplicate-last", job_data=jobs + [{**jobs[0], "conclusion": "failure"}])
    add("failed-verify", job_data=[{**jobs[0], "conclusion": "failure"}, jobs[1]])
    add("failed-release", job_data=[jobs[0], {**jobs[1], "conclusion": "failure"}])
    add("overlap", job_data=[jobs[0], {**jobs[1], "started_at": "2026-01-01T00:00:59.123456789Z"}])
    add("null-times", job_data=[{"name": "verify", "conclusion": "success"}, {"name": "release", "conclusion": "success", "started_at": None}])
    add("unselected-bad-time", job_data=jobs + [{"name": "irrelevant", "started_at": "bad"}])
    add("missing-selected-bad-time", job_data=[{"name": "irrelevant", "started_at": "bad"}])
    add("offset-times", job_data=[{**job, "started_at": job["started_at"].replace("Z", "+02:00"), "completed_at": job["completed_at"].replace("Z", "+02:00")} for job in jobs])
    for status in [403, 404, 500]:
        add("http-" + str(status), status=status)
    for index, body in enumerate([b"", b"{", b"null", b"[]", b'{"workflow_runs":null}', b'{"workflow_runs":[]} trailing', b'{"workflow_runs":[{"id":"bad"}]}']):
        add("json-" + str(index), body=body)
    # Deliberately retain complete unstable map-order observations. No waiver.
    output.append({"id": "assets-multiple-missing", "input": {"op": "assets", "version": VERSION,
        "config": {"ProjectName": "demo", "Builds": [{"Binary": "demo", "Goos": ["linux", "darwin"], "Goarch": ["amd64", "arm64"]}]}, "assets": []}, "ordering_probe": True})
    return output


def asset_cases() -> list[dict]:
    """Exercise downloads and complete verification without executing a foreign object."""
    target = "windows" if platform.system() == "Darwin" else "darwin"
    extension = ".zip" if target == "windows" else ".tar.gz"
    binary = "demo.exe" if target == "windows" else "demo"
    names = [f"demo_{VERSION}_{target}_amd64{extension}", f"demo_{target}_amd64{extension}"]
    config = {"ProjectName": "demo", "Builds": [{"Binary": "demo", "Goos": [target], "Goarch": ["amd64"]}]}
    contents = archive([(binary, native(target, "amd64"))], zipped=target == "windows")
    payloads = {name: contents for name in names}
    assets = [{"name": name, "browser_download_url": "<api>/assets/" + name} for name in ["checksums.txt", *names]]

    def fixture(case_id, *, changed=None, sums=None, status=None, op="assets"):
        data = {**payloads, **(changed or {})}
        checksums = "".join(f"{hashlib.sha256(data[name]).hexdigest()}  {name}\n" for name in names) if sums is None else sums
        routes = {"/assets/" + name: {"body": encoded(raw)} for name, raw in {**data, "checksums.txt": checksums.encode()}.items()}
        if status is not None:
            routes["/assets/checksums.txt"]["status"] = status
        value = {"op": op, "version": VERSION, "config": config, "assets": assets, "token": "fixture-token"}
        return {"id": case_id, "input": value, "routes": routes, "foreign_target": target}

    output = [fixture("assets-success"), fixture("assets-http-failure", status=403),
              fixture("assets-malformed-checksums", sums="malformed\n")]
    sums = {name: hashlib.sha256(contents).hexdigest() for name in names}
    output.append(fixture("assets-one-missing-checksum", sums=f"{sums[names[1]]}  {names[1]}\n"))
    output.append(fixture("assets-one-wrong-checksum", sums=f"wrong  {names[0]}\n{sums[names[1]]}  {names[1]}\n"))
    output.append(fixture("assets-one-malformed-archive", changed={names[0]: b"not an archive"}))
    output.append(fixture("assets-one-missing-member", changed={names[0]: archive([("nested/" + binary, b"ignored")], zipped=target == "windows")}))
    wrong = native(target, "arm64")
    output.append(fixture("assets-one-wrong-binary", changed={names[0]: archive([(binary, wrong)], zipped=target == "windows")}))
    empty = {"ProjectName": "demo", "Builds": [{"Binary": "demo"}]}
    output.append({"id": "assets-empty-targets", "input": {"op": "assets", "config": empty, "version": VERSION,
        "assets": [assets[0]], "token": "fixture-token"}, "routes": {"/assets/checksums.txt": {"body": encoded(b"")}}})
    unexpected = copy.deepcopy(output[-1])
    unexpected["id"] = "assets-unexpected-retains-later-reports"
    unexpected["input"]["assets"].append({"name": "extra", "browser_download_url": "<api>/assets/extra"})
    unexpected["routes"]["/assets/extra"] = {"body": encoded(b"extra")}
    unexpected["routes"]["/assets/checksums.txt"] = {"body": encoded((hashlib.sha256(b"extra").hexdigest() + "  extra\n").encode())}
    output.append(unexpected)
    workflow = http_cases()[0]
    tag = "v" + VERSION
    release_path = "/repos/alexgorbatchev/cron-person-cli/releases/tags/" + tag
    yaml = f"project_name: demo\nbuilds: [{{binary: demo, goos: [{target}], goarch: [amd64]}}]\n"
    for case_id, failure in [("verify-success", None), ("verify-workflow-failure", "workflow"), ("verify-release-failure", "release"), ("verify-workflow-and-release-failures", "both")]:
        case = fixture(case_id, op="verify")
        case["input"]["version"] = tag
        case["input"]["text"] = yaml
        case["routes"].update(copy.deepcopy(workflow["routes"]))
        case["routes"][release_path] = {"json": {"assets": assets}}
        if failure in ["workflow", "both"]:
            path = next(path for path in case["routes"] if "/workflows/" in path)
            case["routes"][path]["json"]["workflow_runs"][0]["conclusion"] = "failure"
        if failure in ["release", "both"]:
            case["routes"][release_path] = {"status": 404, "body": encoded(b"not found")}
        output.append(case)
    return output


def compatibility_cases() -> list[dict]:
    result = [{"id": f"errno-{code}", "input": {"op": "errno", "code": code}}
              for code in (2, 3, 5, 32)]
    success = copy.deepcopy(next(case for case in http_cases() if case["id"] == "workflow-success"))
    runs_path, _jobs_path = success["routes"]

    def add(name, hops):
        case = copy.deepcopy(success)
        case["id"] = "redirect-" + name
        case["api_host"] = "api.verifier.test"
        case["observe_headers"] = True
        response = case["routes"].pop(runs_path)
        previous = runs_path
        for path, destination, status in hops:
            case["routes"][previous] = {"status": status, "headers": {"Location": destination}}
            previous = path
        case["routes"][previous] = response
        result.append(case)

    for status in (301, 302, 303, 307, 308):
        add(f"same-host-{status}", [("/redirected", "/redirected", status)])
    prefix = "/repos/alexgorbatchev/cron-person-cli/actions/workflows/release.yml/"
    add("relative-path", [(prefix + "next", "next", 302)])
    add("encoded-dot-path", [(prefix + "%2e%2e/next", "%2e%2e/next", 302)])
    add("space-path", [("/next%20part", "/next part", 302)])
    add("backslash-path", [("/next%5Cpart", "/next\\part", 302)])
    add("subdomain", [("/redirected", "<sub-api>/redirected", 302)])
    add("unrelated-host", [("/redirected", "<other-api>/redirected", 302)])
    add("not-a-subdomain", [("/redirected", "<not-sub-api>/redirected", 302)])
    add("sticky-stripping", [("/untrusted", "<other-api>/untrusted", 302),
                             ("/returned", "<named-api>/returned", 302),
                             ("/child", "<sub-api>/child", 302)])
    add("trusted-then-untrusted", [("/child", "<sub-api>/child", 302),
                                    ("/untrusted", "<other-api>/untrusted", 302)])
    # Go refuses redirect 10 before request 11.
    add("ten-request-limit", [(f"/hop-{index}", f"/hop-{index}", 302) for index in range(1, 12)])
    no_location = copy.deepcopy(success)
    no_location.update(id="redirect-without-location", api_host="api.verifier.test", observe_headers=True)
    no_location["routes"][runs_path] = {"status": 302}
    result.append(no_location)
    # Asset requests never receive the API token, including trusted redirects.
    asset_case = copy.deepcopy(next(case for case in asset_cases() if case["id"] == "assets-success"))
    asset_case.update(id="redirect-asset-token-isolation", api_host="api.verifier.test", observe_headers=True)
    for asset in asset_case["input"]["assets"]:
        asset["browser_download_url"] = asset["browser_download_url"].replace("<api>", "<named-api>")
    first = next(iter(asset_case["routes"]))
    asset_case["routes"]["/redirected-asset"] = asset_case["routes"].pop(first)
    asset_case["routes"][first] = {"status": 302, "headers": {"Location": "<sub-api>/redirected-asset"}}
    result.append(asset_case)
    return result


@contextlib.contextmanager
def serving(routes: dict, *, tls_context=None, network=False):
    requests = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def setup(self):
            if tls_context is not None or routes.get("__observe_network"):
                self.request.settimeout(2)
            super().setup()
            if routes.get("__observe_network"):
                requests.append({"client_peer": f"{self.client_address[0]}:{self.client_address[1]}"})

        def do_CONNECT(self):
            requests.append({"connect": self.path, "proxy_authorization": self.headers.get("Proxy-Authorization", "")})
            if routes.get("__observe_network"):
                requests[-1]["client_peer"] = f"{self.client_address[0]}:{self.client_address[1]}"
            if "__connect_response" in routes:
                self.connection.sendall(base64.b64decode(routes["__connect_response"]))
                self.close_connection = True
                return
            self.send_response(routes.get("__connect_status", 407))
            self.end_headers()

        def do_GET(self):
            request = {"path": self.path, "authorization": self.headers.get("Authorization", "")}
            if routes.get("__observe_headers"):
                request.update(host=self.headers.get("Host", ""), referer=self.headers.get("Referer", ""))
            if routes.get("__observe_wire"):
                request.update(authorization_bytes=encoded(self.headers.get("Authorization", "").encode("latin1")),
                               proxy_authorization_bytes=encoded(self.headers.get("Proxy-Authorization", "").encode("latin1")))
            if routes.get("__observe_network"):
                request["client_peer"] = f"{self.client_address[0]}:{self.client_address[1]}"
            requests.append(request)
            target = urlsplit(self.path)
            route_path = target.path + ("?" + target.query if target.query else "") if target.scheme else self.path
            response = routes.get(route_path, {"status": 404, "body": encoded(b"not found")})
            data = json.dumps(response["json"], separators=(",", ":")).encode() if "json" in response else base64.b64decode(response.get("body", ""))
            if "raw_response" in response:
                self.connection.sendall(base64.b64decode(response["raw_response"]))
                self.close_connection = True
                return
            time.sleep(response.get("header_delay", 0))
            self.send_response(response.get("status", 200))
            self.send_header("Content-Length", str(response.get("declared_length", len(data))))
            for name, value in response.get("headers", {}).items():
                self.send_header(name, value)
            try:
                self.end_headers()
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                return
            try:
                if "chunks" in response:
                    for chunk in response["chunks"]:
                        time.sleep(chunk.get("delay", 0))
                        self.wfile.write(base64.b64decode(chunk["body"]))
                        self.wfile.flush()
                else:
                    self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                pass  # An intentional client deadline closed the owned socket.

        def log_message(self, *_args):
            pass

    fixture_errors = []
    class Server(http.server.ThreadingHTTPServer):
        daemon_threads = not (tls_context is not None or network)
        def handle_error(self, request, client_address):
            if not network and tls_context is None:
                return super().handle_error(request, client_address)
            error = sys.exc_info()[1]
            # Certificate rejection closes the owned handshake. Other fixture
            # failures must fail capture rather than disappear into stderr.
            if tls_context is None or not isinstance(error, (ConnectionError, TimeoutError, __import__("ssl").SSLError)):
                fixture_errors.append(repr(error))
    server = Server(("127.0.0.1", 0), Handler)
    if tls_context is not None:
        server.socket = tls_context.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
    thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True)
    thread.start()
    try:
        yield f"{'https' if tls_context is not None else 'http'}://127.0.0.1:{server.server_port}", requests
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
        if thread.is_alive():
            raise RuntimeError("HTTP fixture thread did not terminate")
        if fixture_errors:
            raise RuntimeError("HTTP fixture failures: " + repr(fixture_errors))


def invoke(command: list[str], corpus: list[dict], *, timeout: float = 15,
           evidence: Path | None = None, base_environment: dict | None = None) -> list[dict]:
    case_environment = any("environment" in case for case in corpus)
    if case_environment and len(corpus) != 1:
        raise ValueError("review environment requires one fresh process per case")
    observations = []
    # One server and one process per full recording; EOF is allowed to finish.
    routes = {}
    if evidence is not None:
        evidence.mkdir(parents=True, exist_ok=False)
    tls_wire = None
    with contextlib.ExitStack() as resources:
        tls_context = None
        if corpus and corpus[0].get("tls_fixture"):
            tls_context = review_module().tls_context(corpus[0]["tls_fixture"])
        if corpus and corpus[0].get("network_route") == "tls-stall":
            tls_wire = []
            if evidence is not None:
                # Registered before the server: capture runs after handlers
                # have joined, including when the probe or fixture fails.
                def retain_tls_wire():
                    (evidence / "tls-clienthellos.raw.json").write_text(json.dumps(tls_wire, indent=2) + "\n", encoding="utf-8")
                resources.callback(retain_tls_wire)
            api, requests, tls_wire = resources.enter_context(review_module().tls_stall_server())
        else:
            api, requests = resources.enter_context(serving(routes, tls_context=tls_context, network=bool(corpus and corpus[0].get("observe_network"))))
        port = api.rsplit(":", 1)[1]
        aliases = {"<api>": api, "<named-api>": f"http://api.verifier.test:{port}",
                   "<sub-api>": f"http://child.api.verifier.test:{port}",
                   "<other-api>": f"http://elsewhere.verifier.test:{port}",
                   "<not-sub-api>": f"http://notapi.verifier.test:{port}"}
        aliases["<proxy>"] = api
        aliases["<tls-api>"] = api.replace("http://", "https://")
        if corpus and corpus[0].get("network_route") == "refused":
            # Follow Go's TestDialClosedPortFailFast: keep an established
            # connection alive after closing the listener. A bound-only socket
            # can silently drop SYNs instead of producing a connection refusal.
            with contextlib.closing(socket.socket()) as refused:
                refused.bind(("127.0.0.1", 0))
                refused.listen(1)
                address = refused.getsockname()
                resources.enter_context(contextlib.closing(socket.create_connection(address, timeout=1)))
                connected, _ = refused.accept()
                resources.enter_context(contextlib.closing(connected))
            aliases["<refused>"] = f"http://127.0.0.1:{address[1]}"
            aliases["<refused-proxy>"] = aliases["<refused>"].replace("http://", corpus[0].get("proxy_refused_scheme", "http") + "://", 1)
        if corpus and corpus[0].get("proxy_mode") == "socks":
            proxy_requests = []
            if evidence is not None and corpus[0].get("socks_script") is not None:
                def retain_proxy_wire():
                    # Includes delayed writes after a genuine client deadline;
                    # the compared snapshot remains the one at probe reply.
                    (evidence / "proxy-requests.final.raw.json").write_text(json.dumps(proxy_requests, indent=2) + "\n", encoding="utf-8")
                resources.callback(retain_proxy_wire)
            proxy, proxy_requests = resources.enter_context(review_module().socks_server(api, script=corpus[0].get("socks_script")))
            if corpus[0].get("proxy_scheme") == "socks5h":
                proxy = proxy.replace("socks5://", "socks5h://", 1)
            aliases["<proxy>"] = proxy
            if corpus[0].get("observe_network"):
                aliases["<proxy-endpoint>"] = urlsplit(proxy).netloc.rsplit("@", 1)[-1]
        else:
            proxy_requests = None
        def expanded(value):
            text = json.dumps(value)
            for marker, address in aliases.items():
                text = text.replace(marker, address)
            text = text.replace("<port>", port)
            return json.loads(text)
        def normalized(value):
            if isinstance(value, str):
                for marker, address in sorted(aliases.items(), key=lambda pair: -len(pair[1])):
                    value = value.replace(address, marker)
                    value = value.replace(address.removeprefix("http://"), marker + "-host")
                return value
            if isinstance(value, dict):
                return {key: normalized(item) for key, item in value.items()}
            if isinstance(value, list):
                return [normalized(item) for item in value]
            return value
        def output(name):
            return resources.enter_context((evidence / name).open("wb")) if evidence is not None else io.BytesIO()
        raw_stdout, raw_stderr = output("stdout.raw"), output("stderr.raw")
        partial = output("observations.partial.jsonl")
        process_env = dict(base_environment) if base_environment is not None else None
        if case_environment:
            if process_env is None:
                process_env = dict(os.environ)
            process_env.update(expanded(corpus[0]["environment"]))
        process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, env=process_env, start_new_session=os.name != "nt")
        lines = queue.Queue()
        reader_errors = []
        def read_stdout():
            try:
                for line in process.stdout:
                    raw_stdout.write(line)
                    raw_stdout.flush()
                    lines.put(line)
            except Exception as error:
                reader_errors.append(error)
            finally:
                lines.put(None)
        def read_stderr():
            try:
                while chunk := process.stderr.read1(65536):
                    raw_stderr.write(chunk)
                    raw_stderr.flush()
            except Exception as error:
                reader_errors.append(error)
        readers = [threading.Thread(target=read, daemon=True) for read in (read_stdout, read_stderr)]
        for reader in readers:
            reader.start()
        failure = None
        try:
            for case in corpus:
                routes.clear()
                routes.update(expanded(case.get("routes", {})))
                if case.get("observe_headers"):
                    routes["__observe_headers"] = True
                if case.get("observe_wire"):
                    routes["__observe_wire"] = True
                if case.get("observe_network"):
                    routes["__observe_network"] = True
                requests.clear()
                value = expanded(case["input"])
                if case.get("routes") is not None:
                    value["api"] = aliases["<named-api>"] if case.get("api_host") else api
                if case.get("api_host"):
                    value["fixture_address"] = api.removeprefix("http://")
                if case.get("api_scheme") == "https":
                    value["api"] = value["api"].replace("http://", "https://")
                process.stdin.write((json.dumps(value, ensure_ascii=True, separators=(",", ":")) + "\n").encode())
                process.stdin.flush()
                try:
                    line = lines.get(timeout=timeout)
                except queue.Empty as error:
                    raise RuntimeError(f"transport timed out during {case['id']}") from error
                if not line:
                    raise RuntimeError(f"transport ended during {case['id']}")
                observed = json.loads(line)
                if case.get("observe_network"):
                    if evidence is not None:
                        (evidence / "requests.raw.json").write_text(json.dumps(requests, indent=2) + "\n", encoding="utf-8")
                    peers = {record["client_peer"] for record in requests if "client_peer" in record}
                    peers.update(record["client_peer"] for record in (proxy_requests or []) if "client_peer" in record)
                    if len(peers) > 1:
                        raise RuntimeError("network fixture unexpectedly used multiple client peers")
                    for peer in peers:
                        # Normalize only the actual accepted peer, retaining its
                        # raw address above. Never regex-rewrite arbitrary text.
                        aliases["<client-peer>"] = peer
                observed["error"] = normalized(observed["error"]) if case.get("observe_headers") else observed["error"].replace(api, "<api>")
                observations.append({"id": case["id"], "reply": observed,
                                     "requests": normalized(requests.copy()) if case.get("observe_headers") else requests.copy()})
                if proxy_requests is not None:
                    raw_proxy_requests = copy.deepcopy(proxy_requests)
                    if evidence is not None:
                        (evidence / "proxy-requests.raw.json").write_text(json.dumps(raw_proxy_requests, indent=2) + "\n", encoding="utf-8")
                    for record in raw_proxy_requests:
                        if "connect" in record:
                            wire = base64.b64decode(record["connect"])
                            if wire[-2:] == int(port).to_bytes(2, "big"):
                                record["connect"] = encoded(wire[:-2] + b"<api-port>")
                    observations[-1]["proxy_requests"] = normalized(raw_proxy_requests)
                partial.write((json.dumps(observations[-1], ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n").encode())
                partial.flush()
            process.stdin.close()
            process.wait(timeout=timeout)
            for reader in readers:
                reader.join(timeout=5)
            if any(reader.is_alive() for reader in readers):
                raise RuntimeError("transport reader did not terminate")
            if reader_errors:
                raise RuntimeError(f"transport reader failed: {reader_errors!r}")
            remaining = b"".join(line for line in list(lines.queue) if line is not None)
            stderr = raw_stderr.tell()
            if process.returncode != 0 or remaining or stderr:
                raise RuntimeError(f"transport final status={process.returncode}, stdout={remaining!r}, stderr={stderr!r}")
        except BaseException as error:
            failure = error
            raise
        finally:
            cleanup_errors = []
            try:
                NATIVE.Run.stop(process)
            except Exception as error:
                cleanup_errors.append(str(error))
            if not process.stdin.closed:
                try:
                    process.stdin.close()
                except OSError as error:
                    cleanup_errors.append(str(error))
            for reader in readers:
                reader.join(timeout=5)
            if any(reader.is_alive() for reader in readers):
                cleanup_errors.append("transport reader remained alive after group cleanup")
            for stream in (process.stdout, process.stderr):
                stream.close()
            cleanup_errors.extend(str(error) for error in reader_errors)
            if evidence is not None:
                (evidence / "transport.json").write_text(json.dumps({
                    "argv": [str(arg) for arg in command], "pid": process.pid,
                    "exit": process.poll(), "observations": len(observations),
                    "error": None if failure is None else str(failure), "cleanup_errors": cleanup_errors,
                    "stdout_bytes": raw_stdout.tell(), "stderr_bytes": raw_stderr.tell(),
                }, indent=2) + "\n", encoding="utf-8")
            if cleanup_errors:
                if failure is not None:
                    failure.add_note(f"transport cleanup failed: {cleanup_errors!r}")
                else:
                    raise RuntimeError(f"transport cleanup failed: {cleanup_errors!r}")
    return observations


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def review_module():
    path = CRATE / "reference/review_boundaries.py"
    spec = importlib.util.spec_from_file_location("verifier_review_boundaries", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def yaml_module():
    path = CRATE / "reference/yaml_boundaries.py"
    spec = importlib.util.spec_from_file_location("verifier_yaml_boundaries", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def gzip_module():
    path = CRATE / "reference/gzip_boundaries.py"
    spec = importlib.util.spec_from_file_location("verifier_gzip_boundaries", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@functools.lru_cache(maxsize=1)
def unordered_fixture():
    return next(item for item in cases() if item['id'] == 'assets-multiple-missing')


def equivalent(case: dict, first: dict, second: dict) -> bool:
    """Only the retained empty-inventory case has unordered Go map diagnostics.

    Compare complete message bytes and multiplicity; never rewrite observations.
    The input must equal the demonstrated fixture, not merely carry its ID.
    """
    if case.get('id') != 'assets-multiple-missing' or case != unordered_fixture():
        return first == second
    a, b = copy.deepcopy(first), copy.deepcopy(second)
    try:
        left = a['reply'].pop('error').encode('utf-8')
        right = b['reply'].pop('error').encode('utf-8')
    except (KeyError, AttributeError, UnicodeError):
        return False
    expected = Counter([b'missing asset checksums.txt'] + [
        f'missing asset demo{version}_{os_name}_{arch}.tar.gz'.encode('ascii')
        for version in ('', '_' + VERSION)
        for os_name in ('linux', 'darwin') for arch in ('amd64', 'arm64')])
    return a == b and Counter(left.split(b'\n')) == Counter(right.split(b'\n')) == expected


def build_go(destination: Path, *, evidence: Path | None = None, run=None, fresh=False) -> dict:
    if run is None:
        run = NATIVE.Run(argparse.Namespace(evidence=evidence or destination / "build-evidence"))
    timezone_build = HISTORY.capture(run.command, run.env)
    (run.state / "timezone-build.json").write_text(json.dumps(timezone_build, indent=2) + "\n", encoding="utf-8")
    sources = {}
    for name in ["main.go", "native.go"]:
        original = ROOT / "scripts/verify-release" / name
        data = original.read_bytes()
        sources[original.relative_to(ROOT).as_posix()] = hashlib.sha256(data).hexdigest()
        if name == "main.go":
            if data.count(b"func main() {") != 1:
                raise RuntimeError("original main rename is not unique")
            data = data.replace(b"func main() {", b"func originalMain() {", 1)
        (destination / name).write_bytes(data)
    adapter = CRATE / "reference/adapter.go.txt"
    (destination / "adapter.go").write_bytes(adapter.read_bytes())
    sources[adapter.relative_to(ROOT).as_posix()] = sha(adapter)
    binary = destination / ("reference.exe" if os.name == "nt" else "reference")
    started = time.monotonic()
    run.command("build-go-reference", ["go", "build", *(["-a"] if fresh else []), "-o", str(binary), str(destination / "main.go"), str(destination / "native.go"), str(destination / "adapter.go")], timeout=900)
    receipt = {"sources": sources, "binary_sha256": sha(binary), "seconds": time.monotonic() - started,
               "timezone_build": timezone_build,
               "go_version": run.command("go-reference-version", ["go", "version"]).decode().strip(),
               "buildinfo": run.command("go-reference-build-info", ["go", "version", "-m", str(binary)]).decode()}
    return {"binary": str(binary), "receipt": receipt, "environment": run.env}


def record(output: Path, *, candidate: list[str] | None = None):
    output.mkdir(parents=True, exist_ok=False)
    corpus = cases()
    (output / "inputs.jsonl").write_text("".join(json.dumps(case, ensure_ascii=True, separators=(",", ":")) + "\n" for case in corpus))
    (ROOT / ".tmp").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="verifier-4691-", dir=ROOT / ".tmp") as temporary:
        build = build_go(Path(temporary), evidence=output / "go-build")
        (output / "provenance.json").write_text(json.dumps(build["receipt"], indent=2) + "\n")
        originals = []
        for index in [1, 2]:
            observations = invoke([build["binary"]], corpus, base_environment=build.get("environment"), evidence=output / f"original-{index}-transport")
            originals.append(observations)
            (output / f"original-{index}.jsonl").write_text("".join(json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n" for value in observations))
        unstable = [case["id"] for case, first, second in zip(corpus, *originals, strict=True) if not equivalent(case, first, second)]
        (output / "stability.json").write_text(json.dumps({"cases": len(corpus), "unstable": unstable, "ordering_waivers": []}, indent=2) + "\n")
        if candidate:
            actual = invoke(candidate, corpus, base_environment=build.get("environment"), evidence=output / "candidate-transport")
            (output / "candidate.jsonl").write_text("".join(json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":")) + "\n" for value in actual))
            differences = [case["id"] for case, old, new in zip(corpus, originals[0], actual, strict=True) if not equivalent(case, old, new)]
            (output / "diff.json").write_text(json.dumps({"cases": len(corpus), "differences": differences, "unstable_originals": unstable}, indent=2) + "\n")
            review = review_module().record(output / "review-boundaries", build, candidate, globals())
            yaml = yaml_module().record(output / "yaml-boundaries", build, candidate, globals())
            network = review_module().record_network(output / "network-boundaries", build, candidate, globals())
            gzip = gzip_module().record(output / "gzip-boundaries", build, candidate, globals())
            gzip_window = gzip_module().record(output / "gzip-window-boundaries", build, candidate, globals(), window=True)
            yaml_review = yaml_module().record(output / "yaml-review-boundaries", build, candidate, globals(), review=True)
            yaml_numeric = yaml_module().record(output / "yaml-numeric-boundaries", build, candidate, globals(), numeric=True)
            extensions = [review, network, yaml, gzip, gzip_window, yaml_review, yaml_numeric]
            if differences or unstable or any(item["differences"] or item["unstable_originals"] for item in extensions):
                raise SystemExit("strict replay failed; complete replies retained")


class Cancelled(BaseException):
    pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--candidate", nargs=argparse.REMAINDER)
    options = parser.parse_args()
    def cancel(number, _frame):
        raise Cancelled(f"verifier replay cancelled by signal {number}")
    previous = {number: signal.signal(number, cancel) for number in (signal.SIGINT, signal.SIGTERM)}
    try:
        record(options.output.resolve(), candidate=options.candidate)
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


if __name__ == "__main__":
    main()
