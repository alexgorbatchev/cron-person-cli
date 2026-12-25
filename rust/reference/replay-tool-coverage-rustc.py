#!/usr/bin/env python3
"""Instrument the reviewed replay tool without rebuilding its dependencies."""

import os
from pathlib import Path
import sys


def compiler_arguments(arguments, environment):
    manifest = environment.get("CARGO_MANIFEST_DIR")
    selected = environment.get("REPLAY_TOOL_COVERAGE_SOURCE")
    compiling = "--crate-name" in arguments and not any(
        value == "--print" or value.startswith("--print=") for value in arguments)
    build_script = any(arguments[index:index + 2] == ["--crate-name", "build_script_build"]
                       for index in range(len(arguments) - 1))
    if (manifest and selected and Path(manifest).resolve() == Path(selected).resolve()
            and compiling and not build_script):
        return [*arguments, "-Cinstrument-coverage"]
    return list(arguments)


if __name__ == "__main__":
    arguments = compiler_arguments(sys.argv[1:], os.environ)
    os.execvp(arguments[0], arguments)
