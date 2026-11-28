---
created_on: 2026-11-28 10:57
last_modified: 2026-11-28 11:29
status: current
---

# Native crontab generation and serialized updates

The native integration library passes all twelve migration gates and all 234
genuine Go observations without declared differences. Linux subprocess tests
establish serialized updates, authorized snapshot use and literal generated
command arguments. The library is published as `0ee4284` and native Unix CLI
integration is exercised in the [application ledger](application-baseline.md).
Native acceptance on the other release platforms remains open.

## Source contract and native API

The original implementation is `internal/crontab/crontab.go`, SHA256
`4d77c9ae765c2faef877d7be639773a922baf071725feca0b94e89c1e5498c03`.
The reviewed source-attribution format credits that actual production file,
fingerprint `13bacaabe560181b`, for all six declared target selections. Tests
receive no source credit. The unchanged size gate counts 646 effective Rust
lines and 534 Go lines, including the genuine adapter and production file.
Source selection is accounting evidence, not platform execution evidence.

| Original surface | Delivered surface | Behavior and side effects |
| --- | --- | --- |
| `Invocation` | `sync::Invocation` | Borrow executable, authorization-store and configuration paths as native paths. Generated jobs carry the absolute store/configuration paths explicitly. |
| `GenerateBlock` | `sync::generate_block` | Render the supplied approved parsed snapshots in order without rereading `.cronrc`. Validate store, configuration, executable and directory/task data in source order. Empty task lists produce no directory section, but directory validation still runs. The block has no final newline. |
| `absRequired` | Private `abs_required` | Reject Unicode whitespace-only paths, resolve through the actual store library's absolute-path implementation and preserve resolving context and typed errors. |
| `quoteCronArg` | `sync::quote_cron_arg` | Preserve arbitrary Unix bytes in one shell argument. Quote single quotes, expose escaped percent signs to cron and separate consecutive backslashes across quote segments. |
| `Preview` | `sync::preview`, `sync::Preview` | Use the actual `Store::schedulable`; retain skipped status/errors and count ready directories, including those with no tasks. A generation failure returns an error without exposing partial counts or skipped results. |
| `Sync` | Unix `sync::sync`, `sync::Synced` | Lock before selecting snapshots; retain the lock through read, merge and installation. Return counts/skips only after successful installation. Actual crontab text/process primitives come from `crontab-rs`. |
| `Uninstall` | Unix `sync::uninstall` | Need only the state directory and crontab process interface. A missing, corrupt or unreadable authorization database cannot prevent removal. Preserve `RemoveBlock` output directly without merge's newline normalization. |
| `lockUpdates` | Private Unix `lock_updates` | Create state directories with mode 0755 and acquire the stable `crontab.lock` through actual OS-held file locks, mode 0600. The lock covers cooperating processes sharing the state directory; release is best effort after the operation, as in Go. |
| `BlockStart`, `BlockEnd`, `MergeCrontab`, `RemoveBlock`, system read/write | Existing `crontab_rs::native` dependency | Reuse the independently ported implementation; this unit adds no duplicate parser or process abstraction. |

`Error::error_bytes` preserves diagnostic bytes; `raw_os_error` and the standard
error source retain the underlying store, lock, IO or process failure. Display
uses a lossy text view, so byte-sensitive callers must use `error_bytes`.

Generation retains the entire task command inside one argument after `--`;
environment assignments parsed from the file are not emitted into the crontab.
It rejects CR, LF and NUL in invocation paths, directories, schedules and task
commands at the same boundary as Go. An empty executable selects the actual
running executable, falling back to `cron-person` if lookup fails.

A verified filesystem diagnostic difference was repaired before acceptance:
Go's `MkdirAll` reports the first failing ancestor, while a single Rust
`create_dir_all` error wrapped with the requested path does not. The native
helper now recurses through raw Unix path bytes, reports that ancestor, retains
typed ENOTDIR and maps an embedded NUL to EINVAL. Real Go/Rust probes and native
regressions cover nested paths, NUL, mode bits and error precedence.

## Genuine recordings and scenario boundary

`Scenario` calls actual production Go `GenerateBlock`, `Preview`, `Sync`,
`Uninstall`, store approval and snapshot selection. Its Rust counterpart calls
the actual native libraries. Hex transport preserves path, command, crontab and
error bytes. Normalization is restricted to invocation-owned fixture roots and
the actual default executable path; expected results are never calculated by
the adapters. Neither adapter invokes the user's real crontab: the process
environment contains a fixture-only fake executable and isolated backing files.

The 234 deterministic inputs cover quoting and raw bytes, validation ordering,
relative/absolute paths, deleted working directories, empty files, multiple
tasks/directories, changed/missing/orphaned/directory snapshots, malformed managed
blocks, read/install failures and lock faults. One unknown-operation input
records a genuine adapter error for the error-case gate. These are 234 scenario
observations, not 234 independent concurrency experiments.

The first attempted recording exposed an adapter fixture-location error and is
retained as failed evidence. Embedding the fake executable corrected it before
acceptance. Two valid 233-case originals were then captured byte-identically
before Rust implementation. Adding the explicit failing adapter input produced
two byte-identical 234-case originals. The retained first complete capture and
published candidate corpus have SHA256
`9ac9641d62a812e0be8462fe14d4326ce384df5bfacb40f0b8bc99d7aa8db4a6`.
Existing observations were not edited. There is no `known-diffs.jsonl` waiver.

Authorization JSON remains the real store dependency's approved Rust behavior.
Malformed authorization data is tested natively and in Go reference tests;
these cases do not receive a new cross-language waiver or fabricated expected
observation in this corpus. Named-IANA/custom-`ZONEINFO` compatibility remains
the separate pending loader decision and was not asserted by these scenarios.

## Executed validation

Commands ran from the repository root against the warm primary target directory
`.cache/rust-source-attribution-target`. `TOOL` means the activated
`rust-anything`, version 4.1.0, SHA256
`dfb6b10c826c1393596a498524539d080a98802db5ef4448d4938791f1da31dc`.
The generated bridge remains available by default; native application consumers
disable the bridge feature. Exact argv and wall times are retained in ignored
invocation-owned `.state/` command receipts with adjacent logs.

| Command/check | Executed result | Wall time |
| --- | --- | --- |
| `TOOL record rust/crontab-sync-rs --count 0 --inputs rust/reference/crontab-sync-inputs.jsonl`, twice | 234 identical observations, one genuine thrown adapter error | 1.370 / 1.335 s |
| `TOOL build rust/crontab-sync-rs` | Final real release bridge builds | 0.854 s |
| `TOOL diff rust/crontab-sync-rs --json` | 234/234 exact, no missing observations or mismatches | 2.019 s |
| `TOOL gate rust/crontab-sync-rs --json` | 12/12: formatting, strict Clippy, tests, generated unsafe comments, lockfile, implementation, size, failures, panic policy, build, API, behavior | 3.982 s |
| Default native/replay tests | Seven native tests and two genuine replay/adapter tests pass | Final gate and coverage runs |
| `cargo test --manifest-path rust/crontab-sync-rs/Cargo.toml --locked --offline --no-default-features --test native --message-format=json` | Seven native tests pass | 0.325 s |
| Linux `cargo clippy` with `--locked --offline --all-targets -- -D warnings`, default/plain | Both pass | 0.230 / 0.096 s |
| First-party-only instrumented native and replay tests | 442/452 lines (97.79%), 50/52 functions (96.15%) | 1.548 s |
| `go test -race -coverprofile=<owned-report> ./rust/reference/crontab-sync` | Pass, own-package statement coverage 92.0% | 2.133 s |
| `go vet ./rust/reference/crontab-sync` | Pass | 0.068 s |
| `uv run --no-project python rust/reference/crontab-sync-native.py --go <owned-go-probe> --rust .cache/rust-source-attribution-target/debug/examples/native_probe` | 215 assertions, 14 scenarios, 40 children; all children reaped and fixtures removed | 1.225 s wrapper / 1.174 s harness |
| `TOOL shadow rust/crontab-sync-rs --out ...`, then actual Go old/shadow/new replay | All 234 cases pass in each mode; shadow observes 234 calls, zero mismatches, returns original values | 1.076 / 2.026 / 1.355 s replay |
| Plain standalone native consumer and defined-symbol inspection | Real native operations execute; no `rust_anything_call` or `rust_anything_free` definitions | Final native harness and symbol check |
| Windows x64 GNU strict library Clippy, default/plain | Both compile | 0.086 / 0.152 s |
| Darwin ARM64 strict library Clippy, default/plain | Both compile | 0.871 / 0.116 s |
| `TOOL bench rust/crontab-sync-rs --json` | Go 2.627 ms, Rust 4.601 ms; ratio 0.571x, so Rust is slower | 3.754 s |
| Parent normal root tests/vet/coverage | Pass; unchanged checker accepts every package, 3382/3630 aggregate statements (93.2%) | 2.202 / 0.456 / 59.126 s |

The final root coverage receipt is
`.state/rust-resume-inspection-root-coverage.json` with adjacent stdout/stderr.
It includes this Go reference package after its final formatting changes; both
Go source modification times precede that coverage invocation. The actual
production adapter remains byte-identical to the final genuine recordings.

Coverage includes exactly `src/sync.rs`, `src/port.rs` and `src/entry.rs`.
Generated bridge/wire code, tests, dependencies and vendor macros are excluded.
Default instrumentation runs both native and replay binaries; the retained raw
LLVM export and merged profile describe the final production-source hashes.
No Rust production source changed after that passing report. Fifteen unsafe
uses belong to the generated FFI boundary, each with its generated safety
comment; the native implementation and adapter forbid unsafe code.

The benchmark includes fixture creation, actual store/file IO, process calls,
JSON/hex transport and bridge overhead. It demonstrates no whole-application
speedup. Application performance needs measurement after integration.

## Native process evidence

The real subprocess harness exercises all Go/Rust leader/follower combinations
for Sync followed by Sync or Uninstall. A barrier holds the leader after its
crontab read while an independent OS lock probe verifies ownership. The follower
starts but cannot read until release. Authorization data changes during the
first update; the follower loads the newest authorized snapshot after acquiring
the lock. Exact read/install order, user-entry preservation, last-update output
and a fresh unlocked probe are asserted. Different state directories are not
claimed to serialize; an uncoordinated external writer can be overwritten, as
documented by the original implementation and confirmed by a separate scenario.

Full generated commands execute through `/bin/sh` after simulated cron percent
preprocessing. Binary/configuration paths contain shell metacharacters; the
command contains percent signs, quotes, backslashes and an invalid UTF-8 byte.
A fixture executable captures NUL-delimited argv and proves that the full task
remains one argument, explicit paths survive and command substitutions do not
execute in the outer shell. This is shell-boundary evidence, not execution by
a real cron daemon. FIFO snapshots are skipped without hanging. Zero-umask
probes check nested directory mode 0755 and lock mode 0600.

## Allocation and cleanup

The worker reservation was 150,000,000 newly allocated bytes, including transient
output, within the unchanged parent allowance. Two observed closure snapshots
exceeded that reservation: 172,040,192 bytes after feature/test variants and
161,292,288 bytes after the final gate implicitly built an example executable.
Both were reported to the parent, builds stopped and completed owned executable
outputs retired. Initial forecasts omitted integration-test and implicit example
outputs. Early compiler peaks were not continuously sampled, so these snapshots
are not upper bounds. No larger allocation is asserted retroactively.

The final bounded coverage method instruments first-party code only and reuses
uninstrumented warm dependencies. Its additional allocation was sampled every
25 ms, with a 40,000,000-byte stop limit; the observed maximum was 30,994,432
bytes. Both integration-test binaries were included. Raw merged profiles and
losslessly compressed LLVM exports remain; unique instrumentation outputs were
removed. Ordinary incrementals, shared dependencies, caches and `.venv` remain.

Final cleanup retires completed own test/example executables, generated Go
driver executables and redundant own debug dynamic libraries after consumer
checks. It keeps ordinary native rlibs, the release bridge, normal incrementals,
source, recordings and evidence. The measured retained closure was 117,714,944
bytes before this small ledger/checkpoint was added; the final inode inventory
is retained with the private handoff. Measurement deduplicates
device/inode identities, subtracts the captured baseline and conservatively
includes artifact dependency closures from actual compiler JSON. Concurrent
parent artifact growth is not attributed wholesale to this worker.

Cleanup receipts contain exact removed paths, identities/hashes and allocation
evidence. The failed manual mkdir probe's uniquely owned fixture is removed
after checking for consumers. No worker-owned subprocess, fixture or coverage
scratch remains at handoff. Completed probe binaries must be rebuilt before
rerunning the native harness. No worker commits, pushes or modifications to
parent-owned source, shared maps or CI were made.

## Integration and remaining qualification

Consume `crontab-sync-rs` with `default-features = false`. Import
`crontab_sync_rs::sync`; provide the actual native `Store` and
`crontab_rs::native::SystemCrontab`. The latter carries an explicit environment,
which permits hermetic tests without changing process-global PATH. Normal app
callers should provide their intended inherited environment. Native dependencies
also disable their bridges. The Scenario wrapper is characterization machinery,
not the app integration surface. All methods are synchronous and retain the
underlying process/lock blocking semantics.

Parent integration maps Preview/Sync result counts and actual skipped records
to existing CLI/HTTP behavior, supplies configured executable/store/config paths,
and derives Uninstall's state directory without loading authorization data.
It must preserve raw error bytes where exact diagnostics matter. Generated
commands still need whole-app CLI invocation and real cron acceptance after
wiring. Existing text/process/native foundation acceptance does not qualify
this new library automatically.

Linux x64 execution is established. Windows x64 GNU and Darwin ARM64 strict
library compilation establish type availability only. Native execution on the
other five hosts and this unit's six-target release qualification remain with
the parent. `SystemCrontab` is currently Unix-only, so Sync/Uninstall and their
lock helper are Unix-only here; generation and preview compile on Windows.
Windows process support requires the owning parent/dependency implementation,
not a new subprocess abstraction in this unit. Invalid UTF-8 paths are exercised
on Unix; the Windows fixture adapter rejects non-UTF-8 hex paths. Exhaustive
filesystem races, lock-release faults, current-executable lookup failure and
uncommon OS error text are not established by these finite tests.

## Delivered files

All 29 source paths are relative to the repository root. Exact final SHA256
values are retained in the private handoff inventory; ignored evidence
and target-directory aliases are not publication source.

```text
rust/crontab-sync-rs/.gitignore
rust/crontab-sync-rs/Cargo.lock
rust/crontab-sync-rs/Cargo.toml
rust/crontab-sync-rs/README.md
rust/crontab-sync-rs/cases.jsonl
rust/crontab-sync-rs/examples/native_probe.rs
rust/crontab-sync-rs/go/crontabsyncreference.go
rust/crontab-sync-rs/go/go.mod
rust/crontab-sync-rs/go/go.sum
rust/crontab-sync-rs/go/shadow/crontabsyncreference.go
rust/crontab-sync-rs/go/shadow/crontabsyncreference_test.go
rust/crontab-sync-rs/recorded-from.json
rust/crontab-sync-rs/rust-anything.json
rust/crontab-sync-rs/source-attribution.json
rust/crontab-sync-rs/src/entry.rs
rust/crontab-sync-rs/src/lib.rs
rust/crontab-sync-rs/src/port.rs
rust/crontab-sync-rs/src/sync.rs
rust/crontab-sync-rs/src/wire.rs
rust/crontab-sync-rs/tests/native.rs
rust/crontab-sync-rs/tests/replay.rs
rust/reference/crontab-sync-inputs.jsonl
rust/reference/crontab-sync-inputs.py
rust/reference/crontab-sync-native.py
rust/reference/crontab-sync-probe.go.txt
rust/reference/crontab-sync/crontab.sh
rust/reference/crontab-sync/crontab_sync.go
rust/reference/crontab-sync/crontab_sync_test.go
rust/units/crontab-sync.md
```
