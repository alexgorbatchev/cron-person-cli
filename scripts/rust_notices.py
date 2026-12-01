"""Inventory cached Cargo dependency attribution without building or networking.

Run with uv run --no-project --offline python scripts/rust_notices.py [--check].
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[1]
ATTRIBUTION = re.compile(r"^(?:LICEN[CS]ES?|COPYING|NOTICES?|COPYRIGHT|AUTHORS)(?:[._-]|$)", re.I)
LICENSE = re.compile(r"^(?:LICEN[CS]ES?|COPYING)(?:[._-]|$)", re.I)
# This published crate's README explicitly directs license readers to AUTHORS.
# Keep discovery version-pinned: a new version needs its shipped sources checked.
NONSTANDARD = {("r-efi", "6.0.0"): ("README.md", "See AUTHORS file for details.", "AUTHORS")}


class NoticeError(Exception):
    """The resolved source inventory cannot be established or is stale."""


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def metadata(manifest: Path) -> dict:
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--offline",
               "--no-default-features", "--manifest-path", str(manifest)]
    result = subprocess.run(command, capture_output=True, check=False, timeout=90)
    if result.returncode:
        raise NoticeError(f"offline Cargo metadata failed ({result.returncode}): "
                          + result.stderr.decode("utf-8", errors="replace").strip())
    try:
        return json.loads(result.stdout)
    except (ValueError, UnicodeDecodeError) as error:
        raise NoticeError(f"invalid Cargo metadata: {error}") from error


def graph(document: dict) -> tuple[dict, dict, set, list]:
    packages = {package["id"]: package for package in document["packages"]}
    resolved = document.get("resolve")
    if not resolved or not resolved.get("root"):
        raise NoticeError("Cargo metadata has no resolved application root")
    nodes = {node["id"]: node for node in resolved["nodes"]}
    pending, reached, edges = [resolved["root"]], set(), []
    while pending:
        identity = pending.pop()
        if identity in reached:
            continue
        if identity not in packages or identity not in nodes:
            raise NoticeError(f"incomplete resolved package: {identity}")
        reached.add(identity)
        for dependency in nodes[identity]["deps"]:
            for kind in dependency["dep_kinds"]:
                if kind["kind"] == "dev":
                    continue
                if kind["kind"] not in (None, "normal", "build"):
                    raise NoticeError(f"unknown dependency kind: {kind['kind']}")
                pending.append(dependency["pkg"])
                edges.append((identity, dependency["pkg"], dependency["name"],
                              kind["kind"] or "normal", kind["target"]))
    return packages, nodes, reached, edges


def source_file(root: Path, path: Path) -> tuple[str, bytes]:
    try:
        relative = path.relative_to(root).as_posix()
        path.resolve(strict=True).relative_to(root.resolve(strict=True))
        data = path.read_bytes()
    except (OSError, ValueError) as error:
        raise NoticeError(f"unavailable or escaping attribution path {path.name}: {error}") from error
    if not data.strip():
        raise NoticeError(f"empty attribution text: {relative}")
    try:
        data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise NoticeError(f"attribution is not UTF-8 text: {relative}") from error
    return relative, data


def texts(package: dict) -> tuple[list[tuple[str, bytes]], dict | None]:
    root = Path(package["manifest_path"]).parent
    declared = package.get("license_file")
    if not package.get("license") and not declared:
        raise NoticeError("neither license expression nor license-file is declared")
    paths = {path for path in root.iterdir() if path.is_file() and ATTRIBUTION.match(path.name)}
    if declared:
        paths.add(root / declared)
    hint = NONSTANDARD.get((package["name"], package["version"]))
    discovery = None
    if hint:
        authority, statement, license_path = hint
        _, authority_text = source_file(root, root / authority)
        if statement.encode() not in authority_text:
            raise NoticeError(f"nonstandard license reference is absent from {authority}")
        paths.add(root / license_path)
        discovery = {"reference": authority, "sha256": digest(authority_text),
                     "statement": statement, "license_path": license_path}
    if not declared and not hint and not any(LICENSE.match(path.name) for path in paths):
        raise NoticeError("no shipped root LICENSE/COPYING or established license source")
    files = [source_file(root, path) for path in paths]
    return sorted(files, key=lambda item: item[0]), discovery


def inventory(document: dict, repository: Path, lockfile: Path) -> tuple[dict, dict[str, bytes]]:
    packages, nodes, reached, edges = graph(document)
    lock_bytes = lockfile.read_bytes()
    lock = tomllib.loads(lock_bytes.decode("utf-8"))
    checksums = {(package["name"], package["version"], package.get("source")): package.get("checksum")
                 for package in lock["package"]}
    identities, local, external, blocks, failures = {}, [], [], {}, []
    for identity in sorted(reached):
        package = packages[identity]
        name, version, source = package["name"], package["version"], package["source"]
        features = sorted(nodes[identity]["features"])
        if source is None:
            try:
                path = Path(package["manifest_path"]).resolve().relative_to(repository.resolve()).as_posix()
            except ValueError as error:
                raise NoticeError(f"unclassified local dependency outside repository: {name} {version}") from error
            identities[identity] = f"path+repository:{path}#{name}@{version}"
            local.append({"id": identities[identity], "name": name, "version": version,
                          "manifest": path, "features": features})
            if "bridge" in features:
                failures.append(f"{name} {version}: bridge feature is enabled")
            continue
        identities[identity] = identity
        try:
            files, discovery = texts(package)
            checksum = checksums.get((name, version, source))
            if source.startswith("registry+") and not checksum:
                raise NoticeError("registry source has no Cargo.lock checksum")
        except (NoticeError, OSError) as error:
            failures.append(f"{name} {version}: {error}")
            continue
        records = []
        for path, data in files:
            sha = digest(data)
            blocks[sha] = data
            records.append({"path": path, "sha256": sha, "bytes": len(data)})
        record = {"id": identity, "name": name, "version": version,
                  "source": source, "crate_checksum": checksum,
                  "license": package.get("license"), "license_file": package.get("license_file"),
                  "repository": package.get("repository"), "features": features, "texts": records}
        if discovery:
            record["nonstandard_license_source"] = discovery
        external.append(record)
    if failures:
        raise NoticeError("cannot establish dependency notices:\n" + "\n".join(failures))
    edge_records = [{"from": identities[a], "to": identities[b], "name": name,
                     "kind": kind, "target": target} for a, b, name, kind, target in edges]
    edge_records.sort(key=lambda row: json.dumps(row, sort_keys=True))
    report = {"format": "cron-person-rust-notices/1", "root": identities[document["resolve"]["root"]],
              "selection": "resolved normal/build dependencies, all target edges, no default root features",
              "cargo_lock_sha256": digest(lock_bytes), "bridge_enabled": False,
              "local_packages": sorted(local, key=lambda row: row["id"]),
              "third_party_packages": sorted(external, key=lambda row: (row["name"], row["version"], row["id"])),
              "edges": edge_records, "unique_texts": len(blocks)}
    return report, blocks


def render(report: dict, blocks: dict[str, bytes]) -> bytes:
    introduction = (
        "Rust application third-party source notices\n"
        "Generated by scripts/rust_notices.py from locked offline Cargo metadata.\n"
        "Includes normal/build dependencies across every resolved target edge; excludes dev-only edges.\n"
        "Features are Cargo's resolved feature sets, not evidence of per-target linkage.\n"
        "First-party Go-port and frontend notices are packaged separately.\n"
        "This source inventory does not assert legal compliance.\n"
        "Each file's exact bytes appear once, addressed by SHA256 and byte length below.\n\n"
    ).encode()
    parts = [introduction, json.dumps(report, ensure_ascii=False, indent=2).encode(), b"\n\n"]
    for sha, data in sorted(blocks.items()):
        parts.extend([f"=== BEGIN TEXT sha256={sha} bytes={len(data)} ===\n".encode(), data,
                      f"\n=== END TEXT sha256={sha} ===\n\n".encode()])
    return b"".join(parts).removesuffix(b"\n")


def write_or_check(path: Path, data: bytes, check: bool) -> None:
    if check:
        try:
            current = path.read_bytes()
        except FileNotFoundError as error:
            raise NoticeError(f"missing notice inventory: {path}") from error
        if current != data:
            raise NoticeError(f"stale notice inventory: {path}; regenerate with scripts/rust_notices.py")
    else:
        path.write_bytes(data)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if the packaged inventory is missing or stale")
    parser.add_argument("--output", type=Path, default=ROOT / "rust/app/THIRD_PARTY_NOTICES.txt",
                        help="write or check this inventory path")
    args = parser.parse_args(argv)
    manifest = ROOT / "rust/app/Cargo.toml"
    try:
        report, blocks = inventory(metadata(manifest), ROOT, manifest.with_name("Cargo.lock"))
        data = render(report, blocks)
        write_or_check(args.output, data, args.check)
    except (NoticeError, OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Rust notice inventory failed: {error}", file=sys.stderr)
        return 1
    print(f"Rust notices {'checked' if args.check else 'generated'}: "
          f"{len(report['third_party_packages'])} third-party packages, {len(report['local_packages'])} local packages, "
          f"{len(report['edges'])} target edges, {len(blocks)} texts, bridge=false, sha256={digest(data)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
