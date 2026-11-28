---
created_on: 2026-11-25 08:35
last_modified: 2026-11-28 11:13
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
| Shared JSON compatibility helpers | `port::json::{text, space, quote, structure, syntax}` | Reuse the existing Go-compatible byte replacement, diagnostic quoting, JSON whitespace and structural-context helpers. Syntax diagnostics take the caller's actual Go destination type; configuration continues to pass `config.Config`. |

The Go path wrapper temporarily changes actual environment variables under a mutex and restores them. Rust receives explicit values, so production callers must read the native environment at the application boundary. Invalid NUL environment inputs are refused before creating paths. The file wrapper owns and removes its temporary directory; only that invocation-dependent path is normalized to `CONFIG`.

## Parsing and error behavior

Serde validates JSON grammar and supplies raw values; a narrow lexical scanner preserves Go's container-aware diagnostics and nesting limit of 10,000. The scanner honors quoted strings and escapes and is shared with diagnostic context selection. It does not replace the JSON grammar parser. The pinned `serde-tuple-vec-map` library preserves duplicate fields and input order while borrowing raw values. One decoder handles both configuration levels and returns the first semantic failure after syntax validation; no partial configuration escapes on error. Invalid UTF-8 and unpaired escaped surrogates follow the original replacement behavior, while reported diagnostic offsets refer to original input bytes. Configuration retains exact Go behavior; the authorization-store serialization exception does not apply.

Depth cases cover the boundary, complete/truncated arrays and objects, quoted bracket characters, earlier invalid grammar and trailing values. This exposed eight real mismatches beyond the earlier corpus; the implementation now preserves depth-error precedence without modifying expected outputs.

Native errors retain their original `PathBuf` and I/O source. `error_bytes()` preserves non-UTF-8 Unix paths; `Display` necessarily uses replacement characters. Native application diagnostics must use `error_bytes()` at byte output boundaries. The published filelock implementation supplies OS error wording; display supplies lexical path cleaning, both with default features disabled.

The shared diagnostic entry point is
`json::syntax(error: &serde_json::Error, text: &str, original: &[u8], offsets: &[usize], go_type: &str) -> String`.
Obtain `text` and `offsets` from `json::text(original)` and pass the corresponding
Serde syntax error. A top-level leading-zero number reports the destination
type supplied by the caller, so dashboard requests do not inherit a
configuration-specific diagnostic. Existing public configuration APIs and all
recorded behavior remain unchanged; the JSON module was previously private.
`quote` formats Go diagnostic strings and can emit Go-specific escapes; use a
JSON serializer for response bodies. `structure` supplies depth/container context
after Serde grammar validation, not a standalone grammar validator.

## Measured evidence

| Check | Result |
| --- | --- |
| Original recording | Two fresh genuine Go recordings with the default generated-input count of 200 are byte-identical to each other and to the existing corpus. Corpus: 892 cases (2 defaults, 588 file cases, 302 path/environment cases), SHA-256 `3af57e55efea47253d7c6f04fc27829651dd623eef8353cdc0970a84464b44da`. |
| Differential replay | 892/892 match. Includes real missing/directory/non-directory-parent paths, malformed JSON, duplicate/null fields, unknown fields, integer boundaries/overflow, byte and Unicode cases and depth 10,000 boundaries. |
| Rust coverage | Final shared-helper source: 411/416 lines (98.80%) and 52/53 functions (98.11%), seven tests, 1.041 s. Exact first-party files are `config.rs`, `error.rs`, `json.rs` and `port.rs`; entry contains only module/reexport declarations and has no executable counters. Generated `lib.rs`, `wire.rs`, tests and dependencies are excluded. The JSON helper file has 16/16 functions covered. |
| Plain native feature configuration | Five tests pass with `--no-default-features` in 0.525 s, including the new public-helper contract test. Strict plain all-target Clippy passes in 0.332 s. The earlier independent native consumer linked config/filelock alongside the default display bridge without duplicate FFI symbols; the helper change adds no FFI exports. |
| Go coverage and vet | Production config: 100% statements; reference adapter: 91.5%, with genuine production imports. Both packages pass `go vet`. |
| Generated Go shadow | All 892 observations match in each of old, shadow and new modes. Shadow mode records 892 comparisons and zero mismatches. |
| Gate | Shared-helper source passes all 12 checks in 4.710 s, including fmt, strict Clippy, tests, audited generated FFI unsafe uses, locked dependencies, no placeholders, failing cases, panic review, shared-library build, API and all 892 behavior cases. An independent final diff passes 892/892 with zero mismatches in 0.702 s. |
| Source size | The activated source-attribution tool verifies 93 adapter lines plus 69 actual production lines, excluding adapter tests. The unchanged three-times-plus-fifty limit allows 536 effective Rust lines; the implementation uses exactly 536. Helper exposure retains the limit through equivalent simplifications of control escaping, EOF/context/depth handling and fixture cleanup-result composition. No production logic moves outside the inventory. |
| Cross compilation | Before the shared-helper change, Darwin arm64 and Windows amd64 GNU checks passed with default features disabled. This repair establishes Linux default/plain execution; it adds no platform-specific logic. Current-source native release qualification remains parent-owned. Compilation is not native runtime acceptance. |

The genuine bridge benchmark executes all three exports in 1.509 s. These measurements include adapters and filesystem work and establish no application speedup.

The shared-helper regression checks invalid UTF-8 replacement offsets, unpaired
surrogate replacement, Go control/Unicode quoting, JSON whitespace, quoted
brackets and container context. It then checks the same leading-zero input
through the shared helper with a dashboard destination type and through the
unchanged configuration API with `config.Config`. Existing assertions and all
892 original observations remain intact. No new recording, source fingerprint
change, known-difference waiver or threshold adjustment was needed.

This repair's warm-cache allocation was sampled through command completion.
The largest observed attributable closure was 69,455,872 bytes against an
80,000,000-byte reservation, within the unchanged parent allowance. First-party
instrumentation added at most 17,424,384 sampled bytes; raw merged profiles,
losslessly compressed LLVM exports, source hashes and cleanup receipts remain
in ignored `.state/config-json-helpers/`. The initial reporting assertion
expected an entry-point counter that LLVM does not emit for declarations only;
its completed test/export evidence is retained, and the corrected final report
includes every executable first-party file. Completed owned test executables,
debug dynamic variants and instrumentation are retired only after consumer
checks; ordinary incrementals, native rlibs and shared dependencies remain.
The parent runs aggregate checks and owns publication; this dependency worker
made no commits or pushes.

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
