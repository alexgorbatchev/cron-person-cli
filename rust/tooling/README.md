---
created_on: 2026-11-28 08:02
last_modified: 2026-11-30 18:42
status: current
---

# Migration tool source accounting

The Go characterization adapters call production packages. The migration's size
gate counts those actual implementations through an explicit, reviewed
`source-attribution.json` beside each affected crate. The limit remains three
times the original effective lines plus 50. This does not grant behavioral,
coverage or platform acceptance.

[`source-attribution.patch`](source-attribution.patch) applies to
[`rust-anything` commit 93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b](https://github.com/erkamyaman/rust-anything/commit/93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b),
version 4.1.0. Its SHA-256 is
`369f02623187f49d6fc5e5cb15415f79b43a1379e8d10c844111d012af1a60eb`.
The included upstream code and documentation retain their
[MIT license](LICENSE-rust-anything). This is a local tool modification, not an
upstream release.

From the repository root, reproduce the tool without modifying application
sources or recorded expectations:

```sh
mkdir -p .tmp
tool_source=$(mktemp -d .tmp/rust-anything-source.XXXXXX)
git clone https://github.com/erkamyaman/rust-anything.git "$tool_source"
git -C "$tool_source" checkout --detach 93fb0f1d3cd8fcf35b84e243bd0f3be107ea3b0b
git -C "$tool_source" apply --check "$PWD/rust/tooling/source-attribution.patch"
git -C "$tool_source" apply "$PWD/rust/tooling/source-attribution.patch"
cargo test --manifest-path "$tool_source/Cargo.toml" --target-dir "$PWD/.cache/rust-source-attribution-target" --locked --lib
cargo clippy --manifest-path "$tool_source/Cargo.toml" --target-dir "$PWD/.cache/rust-source-attribution-target" --locked --all-targets -- -D warnings
cargo install --path "$tool_source" --target-dir "$PWD/.cache/rust-source-attribution-target" --locked --force
```

Stop consumers and remove the invocation's exact `tool_source` scratch directory
after installation. Keep normal incremental caches. Restart any already running
migration MCP process, or invoke the newly installed CLI explicitly.

The patch adds `docs/source-attribution.md` with the complete inventory contract.
Source files must be real production Go files in the root module and directly
imported by the adapter. Tests, ignored files, symlink paths, nested modules and
external dependencies are rejected. Explicit Go targets are checked using
offline package selection; this does not execute or compile those platforms.
An inventory fingerprints the selected files and requires genuine fresh
recordings. Missing, malformed or stale provenance fails closed. Removing the
inventory does not silently restore acceptance of an attributed recording.

The activated patch passes 374 upstream library tests and all-target Clippy
with warnings denied. Independent review exercised 100 isolated source-selection
and provenance checks. Each application crate still needs its own gate, native
tests and whole-application replay.

The separate opt-in [`managed-reference.patch`](managed-reference.patch) supports
tool-owned Go main-package references. Its complete source identities are in
[`managed-reference-manifest.json`](managed-reference-manifest.json). Version-three
inventories select pinned files from the original main's actual Go dependency
graph and count the full local Rust crate closure under the same size limit.
Private-main probes preserve selected source except for one declared main-function
rename and add a fingerprinted adapter in owned scratch. The packaged
`docs/source-attribution.md` defines the complete contract and rejection rules.
Staged destinations are created exclusively, so embedded inputs cannot overwrite
selected source or the adapter through filename collisions or filesystem aliases.

Version-four inventories extend ordinary Go library adapters with explicit
standard-library or module source mappings. Every credited file must belong to
the original adapter's actual selected dependency graph, match its pinned owner
and source fingerprint, and be active on each declared target. Root module
replacements are rejected. Discovery and recording share an isolated offline Go
environment; the complete reachable local Rust source closure counts against
the unchanged size limit. Existing version-one inventories keep their contract.
This extension remains inactive until its hosted qualification passes.

The managed-reference qualification workflow measures the complete managed module
and every production submodule, plus the complete ordinary source-attribution
module, against the unchanged 90% line and function
thresholds. It retains the full LLVM export, exact source inventory and raw
profiles, including failed measurements. This is a module coverage result;
whole-tool coverage and application acceptance remain separate.

Apply patches in the order and at the exact digests recorded in
[`application-lift-manifest.json`](application-lift-manifest.json) when also using
[`application-lift.patch`](application-lift.patch). The managed patch includes the
shared source scanner, and the lift patch uses that preimage. These opt-in tool
extensions require their own hosted qualification; they do not change the
installed tool, application defaults or acceptance of any migration unit.
