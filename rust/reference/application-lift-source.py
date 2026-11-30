"""Verify the reviewed lift patch and its source composition without running it."""

import argparse
import hashlib
import json
from pathlib import Path


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_path(root, relative):
    path = Path(relative)
    if path.is_absolute() or not path.parts or any(p in (".", "..") for p in path.parts):
        raise ValueError(f"invalid source path: {relative!r}")
    target = root.joinpath(path)
    if any(part.is_symlink() for part in (target, *target.parents) if part != root.parent):
        raise ValueError(f"source symlink is not accepted: {relative}")
    if not target.resolve().is_relative_to(root):
        raise ValueError(f"source path escapes checkout: {relative}")
    return target


def verify(repo, source, phase):
    repo, source = repo.resolve(), source.resolve(strict=True)
    manifest_path = repo / "rust/tooling/application-lift-manifest.json"
    manifest = json.loads(manifest_path.read_text())
    if manifest["schema"] != "cron-person/application-lift-patch@1":
        raise ValueError("unsupported application lift manifest")
    if manifest["upstreamCommit"] != "93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b":
        raise ValueError("unexpected application lift upstream revision")
    for patch in manifest["patchesInOrder"]:
        path = source_path(repo, patch["path"])
        if digest(path) != patch["sha256"]:
            raise ValueError(f"patch digest differs: {patch['path']}")
    expected_patches = [
        "rust/tooling/source-attribution.patch",
        "rust/tooling/managed-reference.patch",
        "rust/tooling/application-lift.patch",
    ]
    if [p["path"] for p in manifest["patchesInOrder"]] != expected_patches:
        raise ValueError("application lift patch order differs")
    if phase == "preimages":
        expected = {item["path"]: item["beforeSha256"] for item in manifest["files"]}
        if len(expected) != len(manifest["files"]):
            raise ValueError("duplicate lift source path")
    elif phase == "final":
        expected = manifest["combinedSourceSha256"]
        if not expected or not set(item["path"] for item in manifest["files"]).issubset(expected):
            raise ValueError("incomplete composed source inventory")
    else:
        raise ValueError(f"unknown verification phase: {phase}")
    for relative, wanted in expected.items():
        path = source_path(source, relative)
        if wanted is None:
            if path.exists():
                raise ValueError(f"new source already exists: {relative}")
        elif not path.is_file() or digest(path) != wanted:
            raise ValueError(f"{phase} source differs: {relative}")
    return {
        "phase": phase,
        "verifiedSourceFiles": len(expected),
        "manifestSha256": digest(manifest_path),
        "runtimeAcceptance": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    phases = parser.add_mutually_exclusive_group(required=True)
    phases.add_argument("--verify-preimages", type=Path)
    phases.add_argument("--verify-final", type=Path)
    args = parser.parse_args()
    phase, source = ("preimages", args.verify_preimages) if args.verify_preimages else ("final", args.verify_final)
    print(json.dumps(verify(Path(__file__).resolve().parents[2], source, phase), indent=2))


if __name__ == "__main__":
    main()
