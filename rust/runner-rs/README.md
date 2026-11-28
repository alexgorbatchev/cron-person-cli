# runner-rs

Native task execution for the whole-app migration. Use `runner::{Runner,
ExecOptions, Context}` with `default-features = false` to omit bridge symbols.
Execution uses the authorized raw snapshot, native process groups and optional
lock-backed history. See [the unit ledger](../units/runner.md) for acceptance
evidence and integration prerequisites.

## Functions

- `Scenario` (`rust/reference/runner/runner.go:59`) is a fixture adapter for
  characterization; it invokes the real native runner. It requires the default
  `bridge` feature.

## Loop

```sh
rust-anything record .   # record what the Go code does
rust-anything build .    # build the shared library
rust-anything diff .     # run the recorded cases against Rust
rust-anything shadow .   # run both in the app, log mismatches
rust-anything gate .     # fmt, clippy, tests, unsafe, API, diff
```
