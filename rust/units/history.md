---
created_on: 2026-11-25 08:55
last_modified: 2026-11-28 08:44
status: current
---

# History migration ledger

The complete public history surface has a native Rust implementation. All twelve unit gates pass with Linux parity evidence. Application integration, six release targets and native macOS/Windows qualification remain with the parent. This is not a completed whole-app migration.

## Current acceptance checkpoint

The approved [production-source accounting](../tooling/README.md) is active.
The explicit inventory selects four actual production files, with all six
release targets checked for source selection. Adapter calls and platform
limitations remain inventoried below. Two genuine fresh Go recordings take
1.866 and 1.588 seconds and preserve all 3,971 observations byte-for-byte
(SHA-256 `169ef4718b9315545e9586ffc8dfc902d3699c043e750ee5b9a39abfb8f1e4a0`).
The probe build passes in 3.419 seconds. The fresh gate passes all twelve checks
in 4.623 seconds: 3,971/3,971 behavior comparisons and 2,511 effective Rust lines
against 841 Go lines, within the unchanged 2,573-line allowance. Configuration
and history retain exact JSON and timestamp compatibility; the authorization
store's separately approved exception does not apply here.

Earlier blocked size results below are historical evidence, superseded only
for source accounting by this checkpoint. Application integration and native
platform execution are not inferred from a source-selection or unit gate pass.

## Recovery boundary

Runner integration exposed a further Unix replacement diagnostic: replacing
`meta.json` with an empty directory before finalization must return `file exists`,
not the raw rename syscall's `is a directory`. The native implementation now
preserves Go's destination-directory precheck, source-error precedence,
same-file exception and interrupted-syscall retry. The regression also checks
failed-commit temporary cleanup and ordinary file replacement. Actual Go probes
confirm the three error cases and successful replacement in 0.135 seconds.

After the repair, plain native tests pass in 0.880 seconds and all twelve gates
pass in 10.921 seconds, retaining all 3,971 observations. Effective Rust size is
2,532 lines within the existing 2,573-line allowance. Coverage takes 4.744 seconds:
1,819/1,919 first-party lines (94.79%) and 220/239 functions (92.05%); native core
is 1,682/1,777 lines (94.65%) and 204/219 functions (93.15%). The 305 real lifecycle
assertions still pass. Root Go tests and vet pass in 1.579 and 0.388 seconds.
These results supersede the earlier size/coverage measurements only; native
macOS/Windows execution and application acceptance remain open.

The parent owns integration of `rust/history-rs/**`, `rust/reference/history*` and this ledger. Ownership receipts, execution identity and earlier failed commands remain in private task evidence. Resume technical validation from this ledger and `.state/rust-history-timings.jsonl`; do not infer successful app integration from the library results.

## Source and dependency contracts

Read the project instructions, accepted DECISIONS/GLOSSARY, migration plan, platform-semantics/runtime-dependencies research, programming and Rust/Go/Python/testing/storage references, rust-anything SKILL/whole-app, all production history sources/tests and the completed filelock ledger.

Actual source: internal/history/history.go (521 physical lines), recording.go (251), replace_unix.go (10), replace_windows.go (30), plus history_test.go. The analyzer reports 645 effective production lines across four files; it reports recording.go as zero exports and therefore does not inventory the lifecycle methods. Manual inventory below supplies that missing boundary.

Installed Go source inspected: Go 1.26.11 encoding/json scanner/decoder/folding/string encoding, time RFC3339 parsing, filepath/path rules, os creation/read/removal behavior and platform replacement. These are source observations, not guesses about standard library equivalence. .state/rust-history-source-sha256.json identifies production sources, Rust implementation/tests and reference harnesses.

Rust uses sha2 0.10.9 for SHA256, chrono 0.4.45 for calendar arithmetic, serde/serde_json for validated field values, getrandom 0.4.3 for OS randomness, libc for descriptor-relative Unix removal, windows-sys 0.61.2 for replacement, and the verified native filelock-rs library with default-features=false. The analyzer offers no crate mapping for the internal filelock or Windows imports. Serde's default diagnostics, recursion limits, duplicate-field behavior and UTF-8 handling do not match Go; source-derived validation/adaptation is explicit. Go-derived algorithms retain their BSD notice in LICENSE-GO and NOTICES.md.

Cargo's library entry is src/entry.rs. Native history is always exported as history_rs::history. The default bridge feature wraps the untouched generated lib.rs/wire.rs; default-features=false excludes its rust_anything_call/free exports and permits plain Rust dependency integration. The plain feature configuration was executed successfully.

## Complete API and side-effect inventory

| Go source surface | Rust surface and implemented contract |
| --- | --- |
| Trigger; TriggerCron/TriggerManual; Status and all five statuses | GoString byte-backed aliases and exact string constants; unknown persisted values survive. |
| Run and all fields | id, task_id, dir, command, trigger, status, started_at, finished_at, exit_code, error, warnings, truncated. Optional fields match Go omission rules. Run::duration saturates signed nanoseconds and returns zero for unfinished records. |
| TaskID | task_id hashes original directory bytes, one NUL and original command bytes with SHA256; first six bytes become twelve lowercase hex characters. No UTF-8 conversion or canonicalization. |
| DirForStore; New; Log | dir_for_store uses Go lexical platform path rules; new/Log::new retain the root. root/output_path are Rust conveniences. |
| Filter; List; scan | Sorted directory scans exclude directory symlinks/foreign run names; task and directory filters match original bytes. Reverse run-ID order; positive limit applies before missing metadata is skipped. Corrupt/task/read errors propagate. |
| Get; ErrNotFound | get validates timestamp prefix and native path separators, scans sorted task directories and skips missing records. Error::is_not_found preserves the run-not-found sentinel independently of missing filesystem paths. |
| StartOptions; Start | All five option fields. UTC run IDs contain exact six-digit microsecond prefix and four random bytes as eight hex characters. Task/run directories use 0700, output/lock/temp files 0600. Exclusive creation, held lock before initial metadata, task metadata first and owned partial-run rollback on setup failure. |
| Recording.ID/Stdout/Stderr | id and independent StreamWriter handles share one mutex and preserve arbitrary bytes/interleaving. Complete lines receive exact prefixes; 65,536-byte partial chunks bound buffering. |
| streamWriter.Write/flushLocked | Writers accept the complete input and never return capture failure. Both streams continue draining after cap or I/O failure. Partial stdout flushes before stderr at finalization. Rust Write::flush is an explicit no-op; finalization performs the source flush. |
| Recording.Finish | Success writes status/exit zero; actual TaskError input distinguishes numeric process exit, signal and generic failure. Parent process layer supplies the actual outcome. Output capture and metadata/close failures are joined and reported after recording the outcome. |
| Recording.Warn/Reject | Warning order preserved; reject records blocked status and exact reason. Repeated finalization behavior matches the source tests, including closed-output failures. |
| Recording.open/closeFiles/close/writeLineLocked/writeRecordLocked/setWriteErr | Native lock and output creation; final metadata before output close, then lock close last without explicit unlock. Exact cap and truncation notice, retained first capture error and ordered joined finalization errors. Dropping the final owner releases descriptors through RAII; abrupt process exit is independently tested. |
| Retention/Prune/pruneCandidate/creating/dirSize | Age pruning then byte pruning; latest run per task, live OS locks and one-minute incomplete-creation grace are protected. Abandoned/interrupted runs eligible; foreign directories retained. Immediate entry sizes, including symlink sizes, count toward total; missing entries skipped; removal errors joined while other candidates continue. |
| readRun/readMeta/locked | Every liveness check freshly opens the existing run lock read/write, never creating it. Only native contention means live. Missing lock means released; other errors propagate. Reread metadata after a successful probe before deriving interrupted; derived status is never persisted. |
| WriteOutput/writeTail | Raw bytes copied without UTF-8 loss; positive tail matches Go ScanLines, CRLF and the 64KiB token error. Nonpositive tail preserves the Go copy short-write failure; positive tail preserves fmt.Fprintln's short-write handling. Opening, reading and writer errors retain source context. |
| Follow | Open once, emit tail, probe then copy pending bytes, drain once more after release and return fresh final metadata. Context supports cancellation/deadline and bounded polling through a Condvar. Missing output, lock/read/writer and cancellation errors propagate. |
| runDir/outputPath/runStarted/newRunID | Go lexical joins and ID parsing, comma separator acceptance, exact fraction length, year zero, leap-second rejection, suffix parsing and source random-ID format. |
| readJSON/writeJSON/taskInfo | Exact schema/field order, two-space indentation, no trailing LF, HTML/U+2028/U+2029 escapes, invalid-UTF8 replacement per byte, surrogate handling, duplicate/null/case-fold behavior, unknown fields and source JSON/time diagnostics. Iterative JSON validation allows Go's 10,000-container limit without stack recursion. |
| replaceFile Unix/Windows | Unix atomic sibling rename. Windows MoveFileExW(REPLACE_EXISTING), up to 50 attempts with 10ms sleeps only after access-denied/sharing-violation, including final retry sleep. No history fsync was added; source history does not promise store-level power-loss durability. |
| os.RemoveAll dependency behavior | Unix descriptor-relative openat/unlinkat traversal avoids following directory symlinks, reopens 1,024-entry batches and retains the first inaccessible-child error while removing accessible siblings. Windows candidate still uses std removal; its equivalence remains unqualified, as detailed below. |

No production history API was intentionally omitted from the Linux implementation. Time/Context/TaskError/Error are explicit Rust representations of the source boundary types; history does not launch application tasks. No PID-based liveness, state migration or Go fallback is present in the native library.

## Genuine record/diff and limits of that boundary

rust/reference/history/history.go imports and calls actual internal/history. Its five adapters are TaskIDBytes, StoreDirBytes, DecodeRun, DurationRun and Scenario. Scenario actually starts a recording, writes both streams, warns, finishes/rejects, reads raw persisted metadata/output, tails and lists. Nine successful scenarios cover success, failed exit, signal, generic failure, rejection, truncation, interleaving, exact partial chunk and arbitrary bytes. Go failed/signal scenarios obtain real exec.ExitError values. Rust receives the corresponding error data through TaskError; native probes additionally derive exit and signal outcomes from real child processes.

Only observed random run IDs and wall-clock values are normalized in scenario output. Task metadata/output/error bytes and field order are compared. The wrappers do not synthesize expected results.

Recorded 3,971 cases: 378 successes and 3,593 expected errors. The 2,821 explicit inputs add source cases to 1,150 tool-generated cases. The majority are invalid adapter/JSON inputs; this count is not a claim of 3,971 independent lifecycle scenarios.

| Adapter | Success | Expected error |
| --- | ---: | ---: |
| TaskIDBytes | 6 | 258 |
| StoreDirBytes | 14 | 221 |
| DecodeRun | 174 | 1,446 |
| Scenario | 9 | 223 |
| DurationRun | 175 | 1,445 |

The corpus includes JSON state-prefix/byte mutations, typed fields, duplicates, Unicode folding, arbitrary bytes, invalid times, saturation, unknown deep nesting and lexical paths. Native side effects outside this data boundary are checked separately. Corpus and source fingerprints are retained in .state/rust-history-corpus-summary.json and rust/history-rs/recorded-from.json. An auxiliary Python corpus inspection initially used splitlines, which splits literal U+2028/U+2029 inside valid JSON strings; file iteration corrected the inspection without changing the corpus.

## Executed Linux native checks

rust/reference/history-native/main.go calls production Go APIs; tests/support/probe.rs calls the native Rust core. tests/core.rs launches rust/reference/history-native.py through uv run --no-project python from the repository root. The shared root .venv is used and preserved; no direct Python launch remains in history code/harnesses. Earlier direct python3 instrumentation invocations preceded the tooling correction and remain in execution evidence.

The delivery run passed 305 assertions in 0.657 seconds, included in the 2.213-second coverage command:

- Both Go and Rust hold locks while both implementations read/tail/follow their runs. Fresh probes do not release the holder; permissions are checked on actual files/directories.
- Actual exit 7 and SIGKILL child outcomes, ordered warnings, blocked runs, final partial output and final metadata agree. Arbitrary bytes remain intact.
- Recorder normal abandonment and SIGKILL are recognized as interrupted. In the SIGKILL case a spawned sleep child remains alive while both readers verify the released lock; no PID probing is used. The fixture explicitly kills/waits each adopted child.
- Concurrent Go/Rust publishers, list readers and pruners exercise real lock and metadata replacement races.
- Age/size/disabled pruning, newest/live/grace/abandoned/foreign entries, pre-read limit, odd IDs and missing finished locks agree.
- Real permission-denied root/task/lock paths, bad ancestors, corrupt metadata, missing output, directory-as-output read errors and context deadlines agree.
- RLIMIT_FSIZE causes real partial capture failure while both recorders keep accepting/draining task bytes and persist success before returning capture errors. LLVM_PROFILE_FILE=/dev/null is scoped only to that intentional file-size-limit recorder because the limit also truncates LLVM profiles; independent /dev/full Rust tests cover core capture-failure branches.
- A denied pruning subtree retains its child, deletes an accessible sibling and reports the same first error in both languages. A separate Rust unit exercises 1,030 entries, symlink-target preservation and invalid/missing paths.
- Native error-writer cases compare zero, short and failing writes for full output and positive tail. Root paths include embedded NUL, invalid UTF-8 and empty root.

Additional Rust tests cover all outcome classes, repeated close, exclusive creation/setup rollback, final metadata failure/released lock, 64KiB boundaries, invalid-year encoding failure, /dev/full draining/truncation, duration/time, metadata/path behavior and cancellation. Linux-only permission/fault checks ran as the unprivileged repository user. These checks are not native Windows/macOS evidence.

## Executed commands and timings

Run from the repository root. Timed commands use uv run --no-project python .state/rust-history-run.py LABEL COMMAND. Full commands, exits and durations, including failed iterations, are in .state/rust-history-timings.jsonl; each LABEL has a matching log.

| Check | Result | Seconds / evidence label |
| --- | --- | ---: |
| go test -race -count=1 -cover ./internal/history | PASS, baseline 92.8% statements | 3.028; go-baseline |
| rust-anything analyze internal/history --lang go --json --out .state/rust-history-analysis.json | PASS; manual inventory required for methods | 0.015; analyze |
| rust-anything bridge . rust/reference/history/ --out OWNED_SCRATCH --name history-rs | PASS after existing-crate refusal; generated sources preserved; actual unique path in private evidence | 0.123; bridge-scratch |
| rust-anything record rust/history-rs --inputs rust/reference/history-inputs.jsonl | PASS, 3,971 genuine recorded cases | 0.526; record-final |
| rust-anything build rust/history-rs | PASS release shared library | 5.921; build-final; also rebuilt by final gate |
| rust-anything diff rust/history-rs | PASS, 3,971/3,971 | 0.141; diff-final; final gate reconfirmed |
| rust-anything bench rust/history-rs | Executed, 0.41x overall boundary-inclusive speedup | 2.265; bench-current |
| cargo test --manifest-path rust/history-rs/Cargo.toml --no-default-features --lib --test core -- --test-threads=1 | PASS, 5 unit + 8 core tests | 0.421; plain-rust-current |
| cargo llvm-cov --manifest-path rust/history-rs/Cargo.toml --json --output-path .state/rust-history-coverage-delivery.json -- --test-threads=1 | PASS, 5 unit + 9 core + 1 recorded replay test; native 305 assertions | 2.213; coverage-delivery |
| uv run --no-project python rust/reference/history-coverage.py .state/rust-history-coverage-delivery.json .state/rust-history-coverage-summary.json | PASS first-party and core thresholds | 0.043; coverage-threshold-delivery |
| go vet ./rust/reference/history ./rust/reference/history-native | PASS | 0.093; reference-vet-delivery |
| rust-anything gate rust/history-rs | FAIL size only; every other check passes | 6.459; gate-delivery |
| owned instrumentation/scratch cleanup and audit | PASS after active-wrapper audit correction | 0.098; cleanup-verified |

The final gate passes fmt, clippy with warnings denied, tests, all 48 unsafe-use annotations, lockfile, implementation check, recorded error coverage, panic check, release build, all five adapter APIs and 100% behavior comparison. It fails size: 2,511 effective Rust lines / 180 effective Go adapter lines = 13.9x, above the unchanged 3x threshold. The actual production source and translated standard-library contracts are larger than that adapter denominator. This evidence does not authorize changing the denominator or waiving the gate; parent owns the pending source-attribution decision. No adapter padding or gate weakening was performed.

Benchmark ns/call (Go / Rust): TaskIDBytes 41/321; StoreDirBytes 48/325; DecodeRun 814/909; Scenario 35,547/44,094; DurationRun 611/751. Zero functions reach 1.1x. These include bridge/serialization crossing and do not measure the eventual native app integration. No performance improvement is claimed.

## Parent integration checks

The manifest now resolves its repository root with `../..`, removing the generating machine's absolute path. The public ledger keeps source and validation evidence; private execution records retain ownership details. A Windows-only unused-mutability warning in directory creation was repaired without changing Unix permissions or creation behavior.

After those changes, `rust-anything gate rust/history-rs --json` reconfirmed 3,971/3,971 cases and passed all checks except the unchanged size limit in 8.78 seconds. The earlier metadata-only rerun took 1.91 seconds with the same size-only failure. Native application activation remains blocked.

Ordinary own-package Go coverage was subsequently repaired without changing production history behavior: the adapter reaches 109/120 statements (90.8%) and the separate native helper 112/117 (95.7%). Race tests take 4.613 seconds; the unchanged coverage checker passes in 0.617 seconds and vet in 0.097 seconds. The [reference coverage report](../research/history-reference-coverage.md) inventories the six delivered files, exact real-process checks and omissions. No subprocess counters are merged into these percentages.

The manifest now selects only the production `history.go` adapter, excluding tests from size accounting. Two fresh actual Go recordings take 0.465 and 0.214 seconds and preserve all 3,971 observations byte-for-byte. The fresh gate takes 2.118 seconds and fails size only: 2,511 Rust lines / 196 production adapter Go lines. Explicitly inventoried original production source would be reviewed separately under the pending accounting proposal; no tool patch is activated.

`cargo check --manifest-path rust/history-rs/Cargo.toml --locked --no-default-features --target aarch64-apple-darwin` and the corresponding `x86_64-pc-windows-gnu` check passed in 1.43 and 1.54 seconds. Both targets also passed `cargo clippy` with warnings denied after the warning repair; Cargo reports 0.50 and 0.56 seconds in the retained logs. These are source compile/lint checks on Linux, not native platform execution. They do not establish Windows recursive-removal equivalence or complete the six-target release matrix.

## Coverage

The final report covers every executable first-party source file: history.rs, recording.rs, metadata.rs, json.rs, time.rs, paths.rs, platform.rs, removal.rs and port.rs. Generated lib.rs/wire.rs, declarations-only entry.rs, tests/support/integration tests and dependency crates are excluded explicitly; the helper fails if any first-party source file is absent.

| Denominator | Lines | Functions |
| --- | --- | --- |
| Entire first-party implementation, including adapters | 1,806/1,903 = 94.90% | 220/238 = 92.44% |
| Actual native core, excluding port.rs adapters | 1,669/1,761 = 94.78% | 204/218 = 93.58% |

Reports: .state/rust-history-coverage-delivery.json and .state/rust-history-coverage-summary.json. Linux cfg excludes Windows-only statements; this is not a cross-platform coverage claim. Earlier reports and failures remain retained.

## Repairs and preserved failures

Initial replay failures exposed signed versus unsigned timestamp precision, year/offset/RFC3339 diagnostics and JSON formatting differences; these were corrected against actual Go results. Expanded replay found 436 source JSON scanner diagnostic mismatches, fixed by source-derived iterative validation rather than normalizing errors. Native checks exposed directory read-error context and recursive mkdir ancestor-path differences, then denied-child pruning behavior; all were repaired and retested. Short-writer behavior was also corrected against the production Go writer contract.

Initial formatting/clippy/annotation failures were repaired. The final unsafe failure concerned unnecessarily unsafe private errno accessors; their safe raw-pointer-returning signatures now retain documented unsafe libc calls internally. Coverage attempt coverage-4 passed its tests but LLVM rejected an intentionally truncated profile from RLIMIT_FSIZE; that failure remains in .state/rust-history-coverage-4.log. The limited recorder's profiling sink and independent /dev/full coverage resolved it. The first cleanup audit counted its own still-running wrapper scratch as a leak; the corrected audit identifies that live owned directory separately, and the wrapper removes it at command exit. No fixture or process leak was found.

## Remaining acceptance, platform gaps and exact integration step

1. The mandatory size gate now passes under approved production-source attribution. Retain the inventory and genuine recording provenance; changed original sources require review and fresh recording.
2. Parent must wire history-rs with default-features=false into the Rust application and route every exec/task-run attempt, including refusal, through the real recorder. Forward actual process error/exit data via TaskError; finish recording and report history/config/pruning errors after task execution. Connect application cancellation to Context and retain the existing detach/process/session behavior.
3. Parent owns all six target builds and native Linux/macOS/Windows app/process/filesystem tests. This unit executed Linux x86_64 only. The Windows sharing/replace implementation is source-derived but unexecuted. Its std-based recursive-removal candidate has not established Go's descriptor-relative NT traversal, readonly/ACL/reparse-point behavior, continued sibling deletion, or exact child-error paths; it must be characterized and replaced if different. Windows long-path/UTF-16/wide-path error behavior, transient replace retries, handle inheritance and actual filelock integration remain unqualified. macOS flock/close-on-exec, filesystem error wording and rename/prune behavior also require native evidence.
4. Linux fault coverage does not force kernel readdir-iteration EIO, RNG failure, all 10,000 temp-name collisions, or close/EINTR faults. Error paths are implemented against source but those faults are not all injected. Concurrent stress is bounded, not a proof of every filesystem race. Identical run IDs across copied task histories have source-unstable tie ordering; that exceptional tie behavior was not separately qualified.
5. Whole-app shadow/CLI/HTTP/capacity/daemon acceptance and zero fallback confirmation are parent work. No app wiring or runtime shadow was performed from this unit. No UI behavior or command surface was changed here.

## Artifacts and cleanup

Peak measured owned allocation before completed-instrumentation cleanup: 533,250,048 bytes, below the 1,000,000,000-byte limit. After cleanup: approximately 315,949,056 bytes plus the small final ledger/checkpoint reports. Removed only completed rust/history-rs/target/llvm-cov-target (213,254,144 allocated bytes) and owned bridge scratch (4,055,040 bytes). Normal target/debug incremental and target/release outputs remain. Root .venv, shared caches, runtime data and other units were preserved.

Native tests use unique system-temp fixtures, per-build project .tmp children, subprocess deadlines and cleanup registered before fixture removal. Holder/follower groups receive bounded termination then kill on cleanup; deliberate recorder-only SIGKILL preserves its test child until explicitly killed/waited. No history helper processes or owned temp fixtures remain. Unrelated new temp paths are recorded, not deleted. Baseline: .state/rust-history-baseline.json. Final audit: .state/rust-history-cleanup.json.

Implementation files:
- rust/history-rs/src/{entry,history,recording,metadata,json,time,paths,platform,removal,port}.rs; generated src/{lib,wire}.rs retained.
- rust/history-rs/{Cargo.toml,Cargo.lock,.gitignore,README.md,NOTICES.md,LICENSE-GO}.
- rust/history-rs/tests/{core,replay}.rs and tests/support/{probe,paths_internals,platform_internals,recording_internals,removal_internals}.rs.
- rust/history-rs/{rust-anything.json,recorded-from.json,cases.jsonl,go/go.mod,go/historyreference.go}.
- rust/reference/history/history.go, rust/reference/history-native/main.go, rust/reference/history-native.py, rust/reference/history-inputs.py, rust/reference/history-inputs.jsonl and rust/reference/history-coverage.py.
- rust/units/history.md and owned .state/rust-history-* evidence; parent-owned ticket log excluded.

The unit remains open for platform and application acceptance. The parent resumes ownership after the worker's verified handoff; private task records hold lifecycle receipts. Unit gates pass; whole-app completion is not claimed.
