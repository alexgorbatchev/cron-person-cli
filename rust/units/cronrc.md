---
created_on: 2026-11-25 08:22
last_modified: 2026-11-28 09:43
status: current
---

# Cronrc unit evidence

The native unit passes all 12 migration gates and 830 observations, with one approved panic-to-error exception. The original 777-observation prefix is unchanged. This establishes the recorded unit boundary on Linux. Named-IANA/custom-ZONEINFO compatibility remains incomplete; application wiring, complete output acceptance and release-platform execution also remain open.

## Current timezone-prefix checkpoint

UTC, Local, empty names and lexically invalid timezone prefixes now preserve Go's validation order and diagnostics. Two fresh genuine recordings append 53 observations, yielding SHA-256 `d3a91b1cad11285856a577694530fa89bf0472356aded3c86345f0836a2116aa`; the original 777-case prefix retains its checksum below. The corpus contains 349 Describe, 326 ParseBytes, 62 Hash and 93 FileCase calls, with 374 successes, 455 errors and the original panic. The sole known difference remains unchanged.

The current gate passes 12/12 in 6.364 seconds and accepts 830/830 observations. Fifteen default/plain native tests pass, including fresh-process checks with corrupt ZONEINFO and broken local TZ and raw-path read errors. A bridge-disabled consumer links and calls the public APIs. First-party coverage is 714/745 lines (95.84%) and 87/92 functions (94.57%). Source accounting uses 1,013 Rust lines against the unchanged 1,409-line allowance. The earlier 777-case results below describe the preserved original corpus, not coverage of the unresolved named-zone loader.

Actual Go probes establish that named zones require file/ZIP validity and fallback-error precedence beyond the portable fast cases. Maintained timezone libraries differ in those semantics. The existing user decision must resolve the validity-only loader architecture and fallback-data policy before implementation; no extra accepted difference conceals this gap.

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

The raw-path error repair passes all twelve gates in 6.364 seconds: 830/830
observations, with the same single approved exception. Fifteen native tests pass;
plain tests take 1.169 seconds and plain all-target strict Clippy takes 1.810
seconds. Fresh first-party coverage is 714/745 lines (95.84%) and 87/92 functions
(94.57%), measured in 1.888 seconds. Its sampled instrumentation peak is
12,423,168 allocated bytes; owned scratch is removed and normal incrementals
remain. Actual source accounting is 1,013 Rust lines against the unchanged
1,409-line allowance. This repair does not resolve named-zone loader acceptance.

The evaluated croner/cron-descriptor adaptation only matched 547/777 observations and could not preserve ordered diagnostics or prose. Those two dependencies and the probe example are removed. The replacement grammar derives from the exact pinned robfig/cron/v3 v3.0.1 `parser.go`/`spec.go`; the reachable English formatter derives from lnquy/cron v1.1.1 `cron.go`, `parser.go` and `i18n/en.go`. Both upstream MIT notices are retained verbatim in `rust/cronrc-rs/THIRD-PARTY-NOTICES.md`. Seconds, years, locales, Quartz modifiers and a runtime scheduler are not added.

`source-attribution.json` identifies the five actual first-party production Go files behind the adapters, their fingerprints, calling exports and six intended release OS/architecture pairs. These targets describe source selection, not native execution evidence. The activated source-attribution CLI verifies this inventory. Its unchanged size rule is **Rust <= 3 × original Go + 50**: **1,013 Rust nonblank lines / 453 original Go lines**, limit **1,409**. The original denominator includes the adapter and five verified production files; tests and external dependencies are excluded. No source padding or threshold weakening is used.

## Original recordings and accepted difference

The reference adapter imports actual `internal/cronrc`; inputs supply test data rather than expected results. The refreshed recordings retain all **777 observations byte-for-byte**, SHA-256 **`bfddbdd0d1dc52125494d73864ee2a645cb60a25fedefc268677eaeeb757bc55`**. Both refreshed runs use explicit count 30. The corpus contains 368 successes, 408 errors and one inherited panic.

| Boundary | Compared | Accepted exceptions |
| --- | ---: | ---: |
| Describe | 302 | 1 |
| ParseBytes | 320 | 0 |
| Hash | 62 | 0 |
| FileCase | 93 | 0 |
| Total | **777** | **1** |

`Describe("0 9 * ? *")` originally panics with `runtime error: index out of range [-1]`. Rust returns `describing schedule: cannot describe month "?"`. The exact `fn`, `args` and `actual` object from real differential JSON, plus the approval reason, are in the single line of `known-diffs.jsonl`. The original recording is unchanged. No other exceptions are configured.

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
- Direct `Describe("TZ=America/New_York 0 * * *")` still differs: Go loads the named zone before reporting four remaining fields; Rust reaches an integer diagnostic. UTC/Local/empty/invalid-name cases are repaired. Ordinary task parsing classifies prefixed lines as environment assignments. Full named-zone/custom-ZONEINFO validity and fallback diagnostics await the loader decision; no additional known difference is configured.
- Arbitrary non-UTF-8 path rendering, invalid UTF-8 in schedule diagnostics, failed cwd lookup, Windows drive/UNC/case/share behavior and locale/OS error wording are not exhaustively compared. Command/environment byte preservation is tested.
- Opened-file replacement/growth races, injected metadata/read failures after opening, unprivileged permission failures and symlink loops are not exhaustively exercised. Windows symlink fixtures require the platform's normal privileges.
- Source versions and notices are verified; distributing notices with final release payloads remains the packaging owner's responsibility.

## Evidence and cleanup

The durable claim receipt precedes code changes. Final logs have a worker-specific prefix; `.state/rust-cronrc-timings.jsonl` retains final and failed intermediate runs. Coverage JSON and Go profiles are exported; the example coverage command above uses a new owned output path. Completed instrumentation scratch is removed with `cargo llvm-cov clean`; normal incremental build state and bridge drivers are preserved. Exact disk, fixture/process cleanup, checkpoint and claim-release receipts are retained in the unique implementation checkpoint, separate from standing instructions.
