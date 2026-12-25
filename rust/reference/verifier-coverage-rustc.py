#!/usr/bin/env python3
"""Instrument the verifier and its actual shared timezone dependency only."""

import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]


def compiler_arguments(arguments, environment):
    manifest = environment.get("CARGO_MANIFEST_DIR")
    selected = {ROOT / "rust/verify-release-rs", ROOT / "rust/go-timezone-rs"}
    compiling = "--crate-name" in arguments and not any(
        argument == "--print" or argument.startswith("--print=") for argument in arguments)
    build_script = any(arguments[index:index + 2] == ["--crate-name", "build_script_build"]
                       for index in range(len(arguments) - 1))
    if manifest and Path(manifest).resolve() in selected and compiling and not build_script:
        return [*arguments, "-Cinstrument-coverage"]
    return list(arguments)


if __name__ == "__main__":
    arguments = compiler_arguments(sys.argv[1:], os.environ)
    os.execvp(arguments[0], arguments)
