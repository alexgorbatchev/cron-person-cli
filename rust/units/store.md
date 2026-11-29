---
created_on: 2026-11-25 09:54
last_modified: 2026-11-29 13:23
status: current
---

# Authorization persistence and scheduling

The native store unit passes all twelve migration gates on Linux, including all
93 genuine recorded scenarios with 16 explicitly approved authorization-data
differences. It includes authorization creation and scheduling eligibility.
Application integration and native macOS/Windows acceptance remain outstanding;
the Go application remains the default.

## Application directory routing

The candidate application's operational parser already preserves literal targets
after `--`. Its store dispatcher redundantly rejected any target beginning with
`-`, delegating valid `allow -- -dir` and `dir check -- -dir` requests to Go. The
dispatcher now consumes those parsed positionals through the native store path.
Explicit migration switches and invalid-arity/help guards remain available.

Prepared paired process regressions cover root aliases, all four directory
operations, six dash-prefixed names, a lone dash without a delimiter, missing and
invalid targets, global flags and store-load precedence. All 113 corresponding
retained-Go characterizations pass in 0.473 seconds. Formatting and whitespace
checks pass; repaired Rust execution and strict Clippy require the next hosted
application run. Existing library gate results do not qualify this CLI repair.

Native diagnostic contexts preserve arbitrary Unix filename bytes, including
initial loads, reloads, failed commits and nested cron-file validation errors.
The Cronrc dependency retains its typed read cause through Store. Actual
filesystem regressions cover byte `ff` without replacing it with Unicode
replacement characters. Display formatting remains a text convenience;
application writers use `error_bytes()`.

After this repair all twelve gates pass in 14.614 seconds, with the unchanged
93 observations and 16 approved exceptions. Default tests and strict Clippy pass
through the gate; plain tests pass in 1.601 seconds and plain all-target Clippy
in 0.541 seconds. Fresh first-party coverage is 600/640 lines (93.75%) and
89/98 functions (90.82%), including the adapter and actual mixed-process
durability checks: 160 assertions and 62 reaped children. Coverage takes
4.739 seconds; its sampled instrumentation peak is 42,364,928 allocated bytes.
Owned instrumentation is removed and the ordinary native probe is restored.

## Shared-target bridge repair

The scenario bridge previously hardcoded the probe under the crate's own
`target/debug` directory and omitted the Windows executable suffix. A real FFI
call failed when Cargo used the application's shared target directory, despite
the native probe being present there. The build script now derives the target
root from Cargo's `OUT_DIR` and embeds its debug probe path with the target OS's
executable suffix. The release bridge intentionally consumes the debug helper
built by the gate's preceding default tests.

All 93 actual FFI requests now complete when launched from `/tmp` with runtime
`CARGO_TARGET_DIR` removed; only the existing 16 authorization-data exceptions
remain. Shared-target default/plain tests and strict Clippy pass. The integrated
native CI default contract route also passes in 2.926 seconds, exercising both
the FFI and independent native fixture routes. The final migration gate after
this build-path repair passes all twelve checks in 12.967 seconds: 93/93 cases,
849 effective Rust lines against 662 original Go lines. Windows runtime behavior
and the new full six-host matrix remain unqualified.

## Source and native API

The port covers `internal/store/store.go` and both platform sync implementations.
The source-attribution manifest credits those three actual production files,
excluding Go tests. The gate counts 851 effective Rust lines against 662 Go
lines (434 production and 228 adapter); the unchanged allowance is 2,036 lines.

| Go surface | Rust surface | Behavior |
| --- | --- | --- |
| `Store`, `NewStore`, `Path`, `DefaultStorePath` | `Store::new`, `Store::path`, `default_store_path` | Lexically absolute paths, native environment defaults and initial state loading. |
| `Record`, `DirStatus` | `Record`, `Time`, `DirStatus` | Raw snapshot identity, UTC authorization timestamps and all seven status names. |
| `load`, `reloadLocked`, `cloneRecordsLocked` | `load`, `reload`, cloned maps | Reload on reads and transactions; preserve persisted key spellings; missing state clears memory. |
| `withFileLock`, `saveRecordsLocked` | `with_file_lock`, `save` | Stable native OS lock, reload under lock, private staged write, sync, close, rename and directory flush. Memory follows the visible commit. |
| `createDirDurably`, `syncDir` | `create_dir_durably`, platform `sync_dir` | Sync newly created directory entries. Windows retains the source no-op directory flush. |
| `tempFileSuffix`, `removeStaleTempFilesLocked` | `create_temp`, `remove_stale` | Restrict cleanup to the original decimal staging namespace under the store lock. |
| `Allow` | `Store::allow` | Read and validate the actual cron snapshot before locking, reject unschedulable paths, then reload, stage and save the original raw bytes/hash and normalized UTC time. |
| `Deny`, `Get`, `List` | `Store::deny`, `get`, `list` | Reload, preserve concurrent external changes, resolve lookup/revocation and return copied, sorted records. |
| `Status`, `Inspect`, `InspectAll`, `classify` | `status`, `inspect`, `inspect_all`, `classify` | One raw snapshot per inspection, regular-file and 1 MiB boundaries, exact SHA256 and error precedence. |
| `Directory`, `Skipped`, `Schedulable`, `Inspection.assess` | `Directory`, `Skipped`, `schedulable`, `assess` | One store load, canonical eligibility, actual cron parsing and explicit skipped-directory reasons. |

`filelock-rs` and `cronrc-rs` are consumed with their bridge features disabled.
Snapshot content remains arbitrary bytes; the scenario transport uses hex for
snapshot, task and environment bytes. Hashing, parsing and authorization decisions
run in the actual implementations. Native errors retain their typed causes and
raw OS error bytes where applicable.

## Original behavior and approved differences

The adapter calls the actual Go production store and cron functions. Fixtures
establish files and observe results; they do not calculate expected decisions.
Only fixture root names, observed random staging names and newly generated
successful authorization timestamps are normalized.

The initial 58 observations are unchanged, byte for byte, as the prefix of the
extended corpus. Its original SHA256 is
`dff64356ce513ade1f6b30e977bf1c5c400d0a59483341a2696209f54381d50c`.
The extension adds 34 actual authorization/scheduling scenarios and one malformed
outer adapter request. The complete 93-case corpus has SHA256
`85a23a9ce54cb0cac6be05ba9431ae6b85df86ffd32df46824deb04f4ae3380a`;
repeated genuine recordings are identical.

The user approved Serde/Chrono behavior for persisted authorization JSON and
timestamps. The 16 entries in `known-diffs.jsonl` identify exact function,
arguments, observed Rust value and reason: fifteen original JSON/time cases and
one scheduling error caused by malformed persisted authorization JSON. They do
not authorize differences in cron parsing, snapshots, hashing, configuration or
history. The unchanged original values remain recorded. The malformed outer
request matches Go's error without an exception.

## Executed Linux validation

| Check | Result | Wall time |
| --- | --- | --- |
| Activated `rust-anything gate rust/store-rs --json` | All 12 gates pass; 93/93 cases, including 16 declared differences | 14.614 s |
| Ordinary Go race/coverage tests: production, reference, native helper | 94.1%, 94.1%, 92.3% own-package statements | 2.813 s |
| Go vet for those packages | Pass | 0.090 s |
| Rust default-feature tests and strict Clippy | Pass through the gate; nine tests | Included above |
| Rust plain-feature tests | Eight tests pass | 1.601 s |
| Plain all-target strict Clippy | Pass | 0.541 s |
| Rust first-party coverage | 600/640 lines (93.75%); 89/98 functions (90.82%) | 4.739 s |
| Actual mixed Go/Rust process harness | 160 assertions; 62 children reaped | Included in native tests |
| Plain consumer build | Native store linked with bridge disabled | 0.668 s |
| Execute plain consumer and inspect defined symbols | Pass; no bridge call/free symbols; fixture removed | Executed after build |
| Restore default native probe | Pass | 0.693 s |
| Actual old/shadow replay | 93 calls; 16 declared differences; original results returned | 1.937 s |
| Scenario benchmark | Go 2.221 ms; Rust 15.254 ms; Rust 6.87 times slower | 3.667 s |
| Remove completed coverage instrumentation | Reports retained; normal incrementals preserved | 0.135 s |

Coverage includes the native production implementation and first-party adapter.
Tests and generated bindings/wire code are excluded from coverage, not from
behavior validation. The benchmark includes fixtures, transport and a native
child per Rust scenario; it does not measure application store performance.

## Native process and failure evidence

All four Go/Rust reader/writer pairings use separate processes and real OS locks.
A blocked writer sees changes committed before its lock acquisition; external
revocation and retained records survive. The lock inode remains stable and state
and lock modes are private.

The harness exercises raw CRLF/invalid-UTF8 snapshots, corrupt reloads, missing
state, failed rename memory consistency, selective staging cleanup, and eight
killed-writer rounds per language with opposite-language recovery. Actual syscall
injection covers stage sync EIO, post-commit directory sync EIO, rename EACCES
and write ENOSPC. Traces establish stage sync before rename before directory sync.
New nested directories honor umask; parent-sync failure prevents the transaction.

Authorization/scheduling contracts additionally exercise actual cron validation,
canonical eligibility, changed snapshots, invalid byte transport, timestamp
normalization, lock serialization and preservation of an existing record when
authorization fails. No PID probing substitutes for native lock ownership.

## Integration and evidence limits

The original 43/58 behavior and adapter-only size failures are superseded by the
approved authorization-data decision, completed source APIs and reviewed actual
source accounting. No gate threshold or original expected result was weakened.

This is Linux unit acceptance. Application wiring, full CLI/HTTP replay and
native six-platform execution are still required. Windows replacement/share
semantics, native macOS durability, store-specific inheritance/thread stress,
forced close/EINTR failures, filesystem read/metadata races and physical power
loss are not established by these checks. Entropy failure and random-name
collision exhaustion do not reproduce Go's private RNG internals. Malformed
adapter schemas beyond the recorded requests remain a transport limitation.
The authorization-data decision permits Serde acceptance/diagnostics, including
persisted path encoding; it makes no broader compatibility claim.

Ignored evidence retains immutable prefixes, repeated recordings, exact command
argv, timings, coverage JSON, native traces, process receipts, benchmark results,
shadow results and the successful gate. Completed coverage instrumentation and
owned fixtures are removed; normal incremental caches remain. Parent task
records own publication, application integration and native acceptance.
