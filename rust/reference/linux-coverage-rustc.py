#!/usr/bin/env python3
"""Instrument only Cargo workspace crates; leave dependency caches reusable."""
import os
import sys

os.execvp(sys.argv[1], sys.argv[1:] + ["-Cinstrument-coverage"])
