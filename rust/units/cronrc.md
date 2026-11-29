---
created_on: 2026-11-25 08:22
last_modified: 2026-11-29 08:00
status: current
---

# Cronrc unit evidence

The native unit passes all 12 migration gates and 878 observations, including thirteen exact approved differences. Both the original 777-observation prefix and the later 830-observation prefix are unchanged. The timezone-library decision is implemented and tested on Linux; complete application and release-platform acceptance remain open.

## Current timezone-prefix checkpoint

Empty names, UTC, Local and lexically invalid timezone prefixes preserve Go's validation order and diagnostics. Other names use Jiff 1.0.3's bundled database; nonempty `ZONEINFO` explicitly selects a TZif directory. ZIP archives and Go's fallback search are unsupported, as permitted by ADR-012. Ordinary cronrc assignments still perform no timezone lookup. Original cron grammar, English prose, five-token validation and Sunday normalization are preserved.

Two genuine recordings of 878 calls are byte-identical, SHA-256 `c9288b4846a50bc2c662867b797c68a2f381a99b56c739b39d044d87703d8065`. The preserved 830-call prefix remains `d3a91b1cad11285856a577694530fa89bf0472356aded3c86345f0836a2116aa`. Current counts are 385 Describe, 338 ParseBytes, 62 Hash and 93 FileCase; outcomes are 386 successes, 491 errors and the original panic. Twelve newly observed unknown-zone diagnostics are added to `known-diffs.jsonl`; its original panic-to-error exception remains. Genuine unwaived differential JSON verifies every added `fn`, `args` and `actual` exactly.

Current validation uses the activated rust-anything 4.1.0 tool:

| Check | Result | Seconds |
| --- | --- | ---: |
| Two final `record --inputs rust/reference/cronrc-inputs.jsonl --count 30` runs | 878 calls, byte-identical | 1.981 / 2.109 |
| `build` / `diff --json` | Real bridge; 878/878 accepted, exactly 13 exceptions | 3.166 / 2.069 |
| `gate --json` | 12/12; 1,025 Rust lines / 453 Go, allowance 1,409 | 4.829 |
| Default / bridge-disabled `cargo test --locked --offline` | 16 native tests each | 0.992 / 1.347 |
| Bridge-disabled all-target strict Clippy | Pass; default checked by gate | 1.751 |
| Go race tests / vet for original and adapter | 94.7% / 93.3% statements; pass | 1.932 / 0.108 |
| First-party Rust coverage with warm dependencies | 724/754 lines, 90/95 functions | 2.035 |

Coverage is 96.02% of lines and 94.74% of functions. Every native/adapter implementation module is included; generated FFI/wire code, tests/examples and dependencies are excluded. Invocation-owned instrumentation peaks at 13,733,888 allocated bytes and is removed after retaining JSON and source hashes. Normal incrementals remain.

Actual generated shadow replay runs all 878 calls in old, shadow and new modes. Shadow compares 877 calls, observes exactly the twelve authorized timezone differences and returns originals. The inherited original panic is separately asserted; new mode asserts all thirteen exact accepted results. Generated wrapper bytes are checked against a fresh `shadow --out` result.

The native timezone harness executes 138 actual Go/Rust comparisons across bundled data, valid custom TZif plus corrupt entry, empty/missing directories, valid stored ZIP and corrupt ZIP. There are 84 exact results and 54 authorized loader differences. The checked Linux recording is `rust/reference/cronrc-timezone-observations.jsonl`; only invocation-owned fixture paths are normalized. Reproduce with:

```sh
cargo build --manifest-path rust/cronrc-rs/Cargo.toml --locked --offline --example timezone_probe
uv run --no-project python rust/reference/cronrc-timezone-check.py \
  --rust-probe rust/cronrc-rs/target/debug/examples/timezone_probe \
  --output .state/cronrc-timezone-check \
  --check-recording rust/reference/cronrc-timezone-observations.jsonl
```

Both loaders execute; expected results are never supplied by the inputs. The original helper imports the production Go API. Fixture subprocesses have bounded execution, and their source, binaries and fixtures are removed on success/failure. Rust tests independently assert bundled lookup, strict custom-directory selection, valid/truncated TZif, archive rejection, portable precedence and assignment behavior.

The current bridge benchmark reports original/Rust ratios of 13.57 for Describe, 0.552 for FileCase, 0.391 for Hash and 0.998 for ParseBytes. These include bridge/fixture work and intentional description differences; they establish no application speed claim. The app's locked dependency graph is updated and its 32 native process tests pass. Earlier measurements below are historical checkpoints of the original boundary.

## Integration boundary and source inventory

Implementation paths are `rust/cronrc-rs/**`, `rust/reference/cronrc*` and this ledger. The parent owns integration; original production Go remains the reference.

| Original surface | Native Rust surface | Evidence |
| --- | --- | --- |
| `Task`, `File` | `port::native::{Task, CronFile}` | Byte-valued schedule, command, raw line and environment; path, directory, line number and hashes retained. |
| `Parse(io.Reader, path)` | `port::native::parse` | Scanner boundaries, partial-reader error precedence, byte quoting, assignments and all 320 recorded parse calls. |
| `ParseFile(path)` | `port::native::parse_file` | File hash uses original bytes, independently of scanner-normalized stream hashing. |
| `ComputeHash` | `port::raw::compute_hash` | SHA-256 identity; all 62 recorded hash calls. |
| `ReadFile`, `FindCronrc` | `port::raw::{read_file, find_cronrc}` | 93 genuine file-fixture calls plus native nearest-ancestor, symlink, FIFO/socket and 1 MiB boundary tests. |
| `MaxSize`, read sentinels, nonblocking open | `MAX_SIZE`, `Error::{NotRegular, TooLarge}`, platform open | Typed sentinel distinctions; Linux behavior verified. Windows branch retained, unexecuted. |
| Field grammar and Sunday normalization | private `schedule` module | Source-ordered comma/field failures, signed-64-bit integer errors, masks, names, lists, ranges, steps and Sunday rewrites. |
| `DescribeSchedule`, `descriptionFields` | `port::describe`, private `schedule` and `english` | 302 recorded descriptions, aliases, English/24-hour prose, compact intervals and separate DOM/DOW clauses. |
| Shared Go `%q` formatting | `port::native::quote(&[u8]) -> String` | Public byte-string formatter, directly tested with invalid UTF-8 and escapes; included in first-party coverage. |

Native `parse_file` returns `ParseFileError`, preserving read causes, OS error codes and arbitrary Unix path bytes through `error_bytes()`. Syntax errors keep their original text. The recorded bridge signatures are preserved. Native Rust consumers set `default-features = false`; the default `bridge` feature provides generated FFI comparison exports. The production operations read, inspect, hash and parse; they do not install crontabs, execute tasks or write source files. `FileCase` creates and removes its own test fixtures and is not an application API.

## Source and licensing

The preceding raw-path error repair passed all twelve gates in 6.364 seconds: 830/830
observations, with the same single approved exception. Fifteen native tests pass;
plain tests take 1.169 seconds and plain all-target strict Clippy takes 1.810
seconds. Fresh first-party coverage is 714/745 lines (95.84%) and 87/92 functions
(94.57%), measured in 1.888 seconds. Its sampled instrumentation peak is
12,423,168 allocated bytes; owned scratch is removed and normal incrementals
remain. Actual source accounting is 1,013 Rust lines against the unchanged
1,409-line allowance. The current timezone checkpoint above supersedes these measurements.

The evaluated croner/cron-descriptor adaptation only matched 547/777 observations and could not preserve ordered diagnostics or prose. Those two dependencies and the probe example are removed. The replacement grammar derives from the exact pinned robfig/cron/v3 v3.0.1 `parser.go`/`spec.go`; the reachable English formatter derives from lnquy/cron v1.1.1 `cron.go`, `parser.go` and `i18n/en.go`. Both upstream MIT notices are retained verbatim in `rust/cronrc-rs/THIRD-PARTY-NOTICES.md`. Seconds, years, locales, Quartz modifiers and a runtime scheduler are not added.

`source-attribution.json` identifies the five actual first-party production Go files behind the adapters, their fingerprints, calling exports and six intended release OS/architecture pairs. These targets describe source selection, not native execution evidence. The activated source-attribution CLI verifies this inventory. Its unchanged size rule is **Rust <= 3 × original Go + 50**: **1,025 Rust nonblank lines / 453 original Go lines**, limit **1,409**. The original denominator includes the adapter and five verified production files; tests and external dependencies are excluded. No source padding or threshold weakening is used.

## Original recordings and accepted difference

The reference adapter imports actual `internal/cronrc`; inputs supply test data rather than expected results. The refreshed recordings retain all **777 observations byte-for-byte**, SHA-256 **`bfddbdd0d1dc52125494d73864ee2a645cb60a25fedefc268677eaeeb757bc55`**. Both refreshed runs use explicit count 30. The corpus contains 368 successes, 408 errors and one inherited panic.

| Boundary | Compared | Accepted exceptions |
| --- | ---: | ---: |
| Describe | 302 | 1 |
| ParseBytes | 320 | 0 |
| Hash | 62 | 0 |
| FileCase | 93 | 0 |
| Total | **777** | **1** |

`Describe("0 9 * ? *")` originally panics with `runtime error: index out of range [-1]`. Rust returns `describing schedule: cannot describe month "?"`. The exact `fn`, `args` and `actual` object from real differential JSON, plus the approval reason, remain the first line of `known-diffs.jsonl`. The twelve later timezone exceptions are described in the current checkpoint above. The original recording is unchanged.

Commands run from the repository root using the activated reviewed `rust-anything` 4.1.0 CLI. MCP is not used for these receipts. Timings include command setup/build:

| Check | Final result | Seconds |
| --- | --- | ---: |
| `rust-anything record rust/cronrc-rs --inputs rust/reference/cronrc-inputs.jsonl --count 30` | 777 original observations; required SHA retained | 2.279 |
| Same recording, second refresh | Byte-identical | 2.000 |
| `rust-anything build rust/cronrc-rs` | Real bridge library built | 0.716 |
| `cargo test --manifest-path rust/cronrc-rs/Cargo.toml --locked --no-default-features` | 13 native tests pass | 0.948 |
| `rust-anything diff rust/cronrc-rs --json` | 777/777, one exact known difference | 1.760 |
| `rust-anything bench rust/cronrc-rs --json` | Both implementations executed | 2.023 |
| `rust-anything shadow rust/cronrc-rs` | Generated real Go shadow wrapper | 0.024 |
| Shadow wrapper, all corpus calls | 776 comparisons, zero mismatches, one original panic | 0.084 |
| Same wrapper, new mode | 777 calls, approved error asserted | 0.060 |
| Same wrapper, old mode | 777 original calls, original panic asserted | 0.060 |
| `rust-anything gate rust/cronrc-rs --json` | **12/12 pass**, including real behavior and source-attributed size | **4.976** |
| `go test -count=1 -race -coverprofile=<owned-profile> ./internal/cronrc ./rust/reference/cronrc` | Ordinary Go package coverage passes | 1.812 |
| `go vet ./internal/cronrc ./rust/reference/cronrc` | Pass | 0.143 |
| First-party Rust coverage below | Lines and functions above 90% | 3.991 |

Actual real-shadow execution uses the generated wrapper, not a simulated comparison. The inherited panic interrupts the wrapper before it can increment its comparison counter; it is asserted separately, and new mode asserts the approved Rust error. A clean shadow count therefore equals 776, not 777.

### Coverage

```sh
cargo llvm-cov --manifest-path rust/cronrc-rs/Cargo.toml \
  --ignore-filename-regex '/src/(lib|wire)\.rs$|/tests/|/examples/' \
  --fail-under-lines 90 --fail-under-functions 90 \
  --json --output-path .state/cronrc-native-coverage.json
```

Includes `port.rs`, native/raw/schedule/English modules and the native feature entry. Generated `lib.rs`/`wire.rs`, tests/examples and external dependencies are excluded. The test-only scalar/fixture facade remains included. Covered/total: **656/686 lines (95.63%)**, **79/84 functions (94.05%)**. This includes the public quote formatter. Ordinary race-enabled Go coverage is **162/171 statements (94.7%)** in `internal/cronrc` and **56/60 (93.3%)** in the reference adapter.

Thirteen native tests include all original recordings, raw bytes, quotes/assignments, scanner token limits, errors after partial tokens, exact integer-overflow versus later-invalid-character precedence, hash/read bounds, nearest discovery, symlinks, FIFO/socket rejection and the approved description error. Matching Go tests characterize scanner and integer error precedence without altering the original observations.

### Benchmark

Per-call times from the final genuine benchmark, including bridge and fixture overhead:

| Boundary | Original ns | Rust ns | Original / Rust |
| --- | ---: | ---: | ---: |
| Describe | 18,470.05 | 1,561.48 | 11.83x |
| FileCase | 103,094.05 | 199,454.62 | 0.517x |
| Hash | 1,987.19 | 4,765.17 | 0.417x |
| ParseBytes | 2,444.54 | 2,712.73 | 0.901x |

Only descriptions are faster in this run. The small hash/parse boundary pays JSON/base64/FFI overhead, and FileCase creates real fixtures. These numbers do not establish native application speed or whole-store capacity. Native app consumers bypass these bridge adapters.

## Terminal evidence and integration work

Real termctrl captures at 120 columns by 40 rows show the Go description panic before and the Rust description error after through the generated boundary. Both PNGs and visible text are retained in the private execution evidence and were visually inspected. An actual Go `task list` before capture and the exact isolated scenario are also retained. These are not full native-application acceptance or blind review.

The fixture setup creates an owned directory, a `.cronrc` containing `0 9 * ? * true`, its matching raw SHA-256 authorization record and an empty configuration. It never invokes `allow` or writes a real crontab. Reproduction and capture commands are in the durable task checkpoint; the parent replaces only the CLI binary for its after capture. The integrating parent owns application wiring, migration maps, release packaging/source inventory and the command skill/output documentation update for the approved behavior change.

## Limits and remaining review

- Linux amd64 with Rust 1.100.0 is executed. No native macOS/Windows, other release architectures, older compiler, daemon, whole-app replay, capacity or native CLI after acceptance is claimed.
- Named zones now load through the approved Rust library. Its custom-file validation, ZIP rejection, strict directory selection and diagnostics intentionally differ from Go. The current harness records the exercised differences; every possible TZif encoding, filesystem race and timezone database release is not covered.
- Arbitrary non-UTF-8 path rendering, invalid UTF-8 in schedule diagnostics, failed cwd lookup, Windows drive/UNC/case/share behavior and locale/OS error wording are not exhaustively compared. Command/environment byte preservation is tested.
- Opened-file replacement/growth races, injected metadata/read failures after opening, unprivileged permission failures and symlink loops are not exhaustively exercised. Windows symlink fixtures require the platform's normal privileges.
- Source versions and notices are verified; distributing notices with final release payloads remains the packaging owner's responsibility.

## Evidence and cleanup

The durable claim receipt precedes code changes. Final logs have a worker-specific prefix; `.state/rust-cronrc-timings.jsonl` retains final and failed intermediate runs. Coverage JSON and Go profiles are exported; the example coverage command above uses a new owned output path. Completed instrumentation scratch is removed with `cargo llvm-cov clean`; normal incremental build state and bridge drivers are preserved. Exact disk, fixture/process cleanup, checkpoint and claim-release receipts are retained in the unique implementation checkpoint, separate from standing instructions.
