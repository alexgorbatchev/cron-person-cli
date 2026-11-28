---
created_on: 2026-11-25 08:35
last_modified: 2026-11-28 08:30
status: current
---

# Configuration migration

## Ownership and state

Configuration passes all twelve unit gates on Linux, including the unchanged size limit. Application wiring and native execution on the other release targets remain open. Private ownership receipts and command reports are retained only in ignored `.state/rust-config-*` records and the private tracker. The parent owns integration and public reproduction packaging.

## Complete source boundary

The production source is [internal/config/config.go](../../internal/config/config.go). The reference adapters call it directly; no adapter reproduces its parsing or limit calculations.

| Production API | Native Rust API / reference export | Contracts and observations |
| --- | --- | --- |
| `Config`, `History`, `Default` | `port::{Config, History}`, `Config::default`; `Defaults` | Defaults are 30 retention days, 100 MB total and 10 MB per run. Native fields remain signed 64-bit integers. The wrapper serializes the actual configuration and its calculated limits. |
| `History.MaxOutputBytes`, `History.Retention` | `History::max_output_bytes`, `History::retention`; `Defaults` and `LoadCase` | Preserve zero limits and signed overflow with explicit wrapping shifts/multiplication. Retention age is represented in nanoseconds. |
| `Load` | `port::load(&Path)`, `port::parse`; `LoadCase` | Read a real file; missing files select defaults. Other I/O errors precede parsing. Preserve path bytes in typed errors, JSON duplicate/null merging, Unicode simple field folding, strict unknown fields, type/syntax precedence, trailing-data refusal and negative-value validation. No writes or persistent migration. |
| `DefaultPath` | `port::default_path_os(&OsStr, Option<&OsStr>)`, UTF-8 `default_path`; `DefaultPathCase` | Absolute XDG path wins; relative XDG is ignored. Otherwise use HOME on Unix or USERPROFILE on Windows and the existing `.config/cron-person/config.json` layout. Clean lexically without resolving symlinks. Missing/empty home fails. Native Unix paths retain arbitrary non-NUL bytes. |

The Go path wrapper temporarily changes actual environment variables under a mutex and restores them. Rust receives explicit values, so production callers must read the native environment at the application boundary. Invalid NUL environment inputs are refused before creating paths. The file wrapper owns and removes its temporary directory; only that invocation-dependent path is normalized to `CONFIG`.

## Parsing and error behavior

Serde validates JSON grammar and supplies raw values; a narrow lexical scanner preserves Go's container-aware diagnostics and nesting limit of 10,000. The scanner honors quoted strings and escapes and is shared with diagnostic context selection. It does not replace the JSON grammar parser. The pinned `serde-tuple-vec-map` library preserves duplicate fields and input order while borrowing raw values. One decoder handles both configuration levels and returns the first semantic failure after syntax validation; no partial configuration escapes on error. Invalid UTF-8 and unpaired escaped surrogates follow the original replacement behavior, while reported diagnostic offsets refer to original input bytes. Configuration retains exact Go behavior; the authorization-store serialization exception does not apply.

Depth cases cover the boundary, complete/truncated arrays and objects, quoted bracket characters, earlier invalid grammar and trailing values. This exposed eight real mismatches beyond the earlier corpus; the implementation now preserves depth-error precedence without modifying expected outputs.

Native errors retain their original `PathBuf` and I/O source. `error_bytes()` preserves non-UTF-8 Unix paths; `Display` necessarily uses replacement characters. Native application diagnostics must use `error_bytes()` at byte output boundaries. The published filelock implementation supplies OS error wording; display supplies lexical path cleaning, both with default features disabled.

## Measured evidence

| Check | Result |
| --- | --- |
| Original recording | Two fresh genuine Go recordings with the default generated-input count of 200 are byte-identical to each other and to the existing corpus. Corpus: 892 cases (2 defaults, 588 file cases, 302 path/environment cases), SHA-256 `3af57e55efea47253d7c6f04fc27829651dd623eef8353cdc0970a84464b44da`. |
| Differential replay | 892/892 match. Includes real missing/directory/non-directory-parent paths, malformed JSON, duplicate/null fields, unknown fields, integer boundaries/overflow, byte and Unicode cases and depth 10,000 boundaries. |
| Rust coverage | 404/409 lines (98.78%) and 51/52 functions (98.08%). Generated `lib.rs`, `wire.rs` and integration test source are excluded; native implementation and wrapper behavior are included. All six tests pass in the default bridge configuration. |
| Plain native feature configuration | Four tests pass with `--no-default-features` in 0.490 s. A separate consumer linked native config/filelock alongside the default display bridge and executed successfully without duplicate FFI symbols. |
| Go coverage and vet | Production config: 100% statements; reference adapter: 91.5%, with genuine production imports. Both packages pass `go vet`. |
| Generated Go shadow | All 892 observations match in each of old, shadow and new modes. Shadow mode records 892 comparisons and zero mismatches. |
| Gate | All 12 checks pass in 2.507 s, including fmt, clippy, tests, audited generated FFI unsafe uses, locked dependencies, no placeholders, failing cases, panic review, shared-library build, API and all 892 behavior cases. |
| Source size | The activated source-attribution tool verifies 93 adapter lines plus 69 actual production lines, excluding adapter tests. The unchanged three-times-plus-fifty limit allows 536 effective Rust lines; the implementation uses 533. Simplification removes 74 production lines; all six tests move intact to integration tests. No production logic moves outside the inventory. |
| Cross compilation | Final-source Darwin arm64 and Windows amd64 GNU checks pass with default features disabled. These are compilation results, not native runtime acceptance. The full six-target acceptance workflow remains open. |

The genuine bridge benchmark executes all three exports in 1.509 s. These measurements include adapters and filesystem work and establish no application speedup.

## Files and reproduction

The candidate consists of `rust/config-rs` (manifest, lockfile, recordings/fingerprint, verified source inventory, bridge metadata/wrappers including the generated Go shadow, native `config.rs`, `error.rs`, `json.rs`, `port.rs`, entry point and tests), `rust/reference/config` (genuine Go adapters and tests), `rust/reference/config-inputs.{mjs,jsonl}` and this ledger. Generated FFI exports are isolated behind the default `bridge` feature; `default-features = false` exposes native Rust without those C symbols. The source inventory selects only the actual production configuration file and maps its three adapter exports; the reviewed source-attribution executable is required for recording and gating.

```sh
rust-anything build rust/config-rs
rust-anything diff rust/config-rs --json
rust-anything gate rust/config-rs --json
cargo test --manifest-path rust/config-rs/Cargo.toml --locked --no-default-features
cargo llvm-cov --manifest-path rust/config-rs/Cargo.toml --locked \
  --ignore-filename-regex '/src/(lib|wire)\.rs$' \
  --fail-under-lines 90 --fail-under-functions 90 --json \
  --output-path .state/rust-config-coverage.json
```

Normal checks retain existing goldens. Recording is reserved for deliberate source/input changes and must preserve two original-run agreement. Keep temporary coverage/build resources invocation-owned; retain normal incremental caches and exported reports.

## Remaining work

The portable manifest uses `../..` and the production adapter file. Two fresh genuine original recordings retain every one of the 892 observations byte-for-byte. Refreshing provenance does not authorize changed observations or reduced recording inputs.

Integrate the native API through the real CLI, replay the complete application and execute the six native release targets. Native Windows/macOS execution, uncommon OS errors and filesystem races remain unverified. No full platform, application or cutover acceptance is asserted. Completed coverage instrumentation is removed after report export; normal incremental caches remain retained.
