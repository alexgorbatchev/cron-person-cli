---
created_on: 2026-11-29 08:30
last_modified: 2026-11-29 15:55
status: current
---

# Native history CLI application ledger

Native Unix `task history`, `task log` and live follow are integrated and published in the assembled application. The late stdout-copy diagnostic and obsolete inspection fallback assertion are repaired. Actual Linux and macOS tests retain the exact custom-TZif failure; Windows history still uses the original and fails positive native-route requirements. The history timezone decision remains pending. Native platform acceptance and final lift are incomplete; the default build remains Go.

## Original behavior and native boundary

The reference is the actual checkout's Go CLI at revision `7bc05a25f15e5ca18781c5dfe2ce699341322b1a`, built offline with Go 1.26.11. Expected bytes come from executed Go processes. The final history and inspection tests receive a fresh reference executable through `HISTORY_GO_REFERENCE`; its SHA-256 is `92c1a29341dad229596cde3d30aea306899a3d9e26b5bbe1ee8c348ce6fae4b7`.

The original application loads the authorization store, resolves an optional directory, validates negative counts, then invokes history. These commands do not load configuration or prune history. Listing derives the history directory from the absolute store path, filters directory/task bytes, sorts newest first and defaults to twenty results; zero is unlimited. Log lookup preserves the missing-run hint, header and output ordering. Follow writes its header immediately, polls every 200 ms, streams appends and emits final metadata after the recorder's OS-held lock releases.

Human output preserves statuses, warnings, exit codes, home abbreviation, historical local zone labels and signed millisecond rounding. Agent output preserves tabs/newlines, persisted timestamp offsets and integer milliseconds. Arbitrary argument and output bytes stay byte preserving. The application does not create recordings, modify authorization or configuration, or launch tasks. Interrupted status is inferred from the recording lock.

The application consumes `history-rs` with `default-features=false`: `history::{new,dir_for_store}`, `Log::{list,get,write_output,follow_file}`, `Filter`, `Run::duration`, `Time::format`, `Error::{error_bytes,is_not_found,is_broken_pipe}` and `Context::new`. Store and display dependencies own their existing paths and diagnostics. Chrono 0.4.45 supplies civil arithmetic; Jiff 1.0.3 supplies the candidate local timezone lookup. No supported native case may use the Go fallback unnoticed.

Follow now owns a cloned stdout `File` and passes it to the library. On Linux, the library uses genuine `copy_file_range` where applicable, retries interruption, preserves syscall errors after copying starts, and falls back for append mode or unsupported transfers. Typed broken-pipe errors preserve SIGPIPE behavior. The application does not fabricate syscall context.

## Delivered source inventory

| Path | Responsibility |
| --- | --- |
| `rust/app/src/units/history.rs` | Native history/log rendering, filters, durations, candidate local timezone loading and actual history calls. |
| `rust/app/tests/history.rs` | Actual Go/Rust CLI comparisons, live record/follow fixtures, late output failures and bounded process cleanup. |
| `rust/app/src/cli.rs` | Decimal count parsing and nested history/log arguments. |
| `rust/app/src/units/mod.rs` | History dispatch and independent unit kill switch. |
| `rust/app/tests/inspection.rs` | Removes the obsolete history-fallback requirement and honors the fresh Go reference override. |
| `rust/app/Cargo.toml`, `rust/app/Cargo.lock` | Bridge-disabled history and pinned timezone/arithmetic dependencies. |
| `rust/units/history-cli.md` | Current acceptance boundary and evidence. |

The library's file-copy, typed-error and source-size repairs are inventoried separately in [history.md](history.md). Private source inventories retain exact hashes, commands, durations and complete diffs. Original recordings, thresholds and approved differences are unchanged.

## Native forms and platform limits

Unix native forms are `task history [dir] [--task ID] [--limit N]` and `task log ID [--tail N] [--follow[=true|false]]`, including `-f`, repeated flags with the last value winning, raw bytes and global store/config flags. Configuration flags do not cause a configuration read. Tail defaults to zero.

The native metadata front door handles help and argument/flag diagnostics. The subsequent operational parser canonicalizes nondecimal count forms, alternate boolean spellings, separately passed hyphen-leading values and parent-level count flags for native dispatch. The history CLI regression now requires these forms to avoid fallback; fresh hosted application qualification remains pending. `RUST_ANYTHING_UNIT_HISTORY=original` independently disables the native unit. Non-Unix history commands still explicitly use the original; this is not a standalone cross-platform application yet.

Current six-host qualification executes macOS and Windows tests as well as Linux. Native application R2 fails its enabled custom-TZif regression on Unix and its required native history route on Windows; it establishes no cross-platform acceptance. The candidate Unix loader lacks Go's GOROOT archive fallback. Neither the schedule-description timezone exception nor the authorization-data exception applies to history.

## Historical parent validation

These measurements cover the preceding history/application snapshot. The newly
assembled help, execution and attachment candidate requires fresh hosted
compilation, full unfiltered tests and coverage. The hosted application job keeps
the custom-TZif regression enabled; the historical filtered run below does not
establish its acceptance.

The combined first-party instrumentation run executes six history library unit tests, eight core tests, the 3,971-case genuine replay, 305 native lifecycle assertions and 44 application integration tests. One custom-TZif CLI regression is filtered explicitly because its architectural decision is pending. All executed tests pass. The history and inspection groups compare against the fresh Go binary; other existing application groups retain their established reference fixtures.

Actual process tests cover live output before and after appends, final metadata, tail zero/one, and cancellation by SIGINT/SIGTERM/SIGHUP. Followers run in owned process groups and are reaped; recorder locks remain live after follower termination. Fault cases cover late regular-file size failure, append-mode fallback and a real late closed stdout pipe. No production crontab is invoked.

| Check | Result |
| --- | --- |
| Genuine history gate | 12/12 checks; 3,971/3,971 observations; 10.541 s. |
| Actual implementation size | 2,573 Rust / 841 original Go lines; unchanged allowance 2,573. |
| Default/plain history tests and strict Clippy | Pass. |
| Application strict all-target Clippy | Pass. |
| Combined instrumented run | 305 native assertions and 44 CLI tests pass; one explicit pending timezone regression; 14.521 s including wrapper. |
| First-party history coverage | 1,869/1,982 lines = 94.30%; 236/260 functions = 90.77%. |
| Native history core coverage | 1,732/1,840 lines = 94.13%; 220/240 functions = 91.67%. |
| Changed application slice | 467/469 executable lines = 99.57%; 32/33 functions = 96.97%. |
| New application history unit | 409/412 lines = 99.27%; 27/28 functions = 96.43%. |
| Real terminal comparisons | Four Go/Rust PNG and text pairs match; human/agent history and log; 100 columns by 25 rows. |
| Independent blind screenshot review | No substantiated visual defects in the four final screenshots; narrower terminals and longer values are outside this sample. |

The application slice includes the entire new history unit and executable lines/functions intersecting parser/dispatch additions. All application source files are present in the LLVM export. Tests, dependency source, generated history bridge/wire code and declaration-only entry code are excluded. Linux cfg limits the coverage claim.

Instrumentation reuses ordinary Cargo dependencies and compiles actual first-party sources with direct rustc instrumentation. Lossless profile merging bounds owned scratch; sampled owned allocation is 73,428,992 bytes. The aggregate wrapper sampled 4,913,459,200 bytes, below the unchanged 5 GB ceiling, and found no fixture/process leftovers. Ordinary incrementals remain intact.

LLVM's diagnostic pass identified duplicate function-map records for generated bridge free and `Error::is_not_found`. The retained report contains the genuine executed records (3,971 and 45 calls respectively), plus the unused unit-test copy of `is_not_found`; it remains in the denominator. The generated bridge function is excluded under the existing policy. No exclusion or coverage threshold changed. The diagnostic export mixed debug text with JSON; the exact dump and extracted valid JSON are retained, and both coverage checkers pass against that JSON.

## Remaining acceptance work

[Independent application coverage R1](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46324738578) at `a239bec` executes the full unfiltered history target and retains its custom-TZif failure. Other history tests and the genuine stdin/environment/persisted-history consumer pass. The earlier filtered coverage is not a complete assembled application result. Current coverage accounting also requires exact compiler-alias reconstruction before its unchanged gate can be evaluated.

A real version-one TZif with one type, offset +3600, abbreviation `ONE` and two UTC/local indicators renders `2020-01-01 01:00:00 ONE` in Go and UTC in the candidate. Zero/one indicators match. The preserved regression remains active; accepting library behavior or implementing the narrow Go compatibility layer requires the submitted history timezone decision. Missing-host-zone-data/GOROOT fallback and Windows local time are also unqualified.

The earlier late-write failure is repaired: actual file-to-file follow now preserves `copy_file_range: file too large`, while append fallback preserves the generic write diagnostic. The obsolete inspection assertion is corrected. The initial worker result of 40 passing/three failing tests is historical and superseded by the executed results above.

Before application acceptance, resolve the timezone boundary, rerun its regression, reconcile generated dispatch/dependency metadata and public skill/catalog documentation, complete full application replay, then qualify all six native targets. No installed override, default-build cutover or release has occurred.
