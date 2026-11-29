---
created_on: 2026-11-28 09:11
last_modified: 2026-11-29 13:40
status: current
---

# Native task execution

This ledger gives application integrators and migration reviewers the runner
contract, delivered files and executed evidence. The unit passes all twelve
migration gates on Linux and all 318 recorded scenarios, with exactly three
approved authorization-data differences. Application wiring and native release
platform acceptance belong to the application integration workflow.

## Current application integration repair

The assembled CLI's hosted attachment tests exposed buffered live output:
Rust's default stdout writer retained prompts without a trailing newline while
the task waited for input. The native pump now flushes each default stdout or
stderr write, after recording the same bytes. Provided caller writers retain
their existing Write contract. The paired application regression waits for
partial stdout and stderr before allowing the task to exit. This source change
requires a fresh library gate, coverage and application lifecycle run; previous
receipts below do not qualify the new pump.

At the preceding published source0e2c4bf, hosted run46308919826 passes all
twelve Linux libraries, including the runner's gate and first-party coverage.
That run predates this flush repair. Native release-platform and final whole
application acceptance remain pending.

## Source inventory and native API

The library implements `internal/runner/runner.go`, `process_unix.go` and
`process_windows.go`. The verified production SHA256 values are respectively
`2b5b29000fce159799e6cd3accc305390dc0b301ed34fe4c412d5ab1a60f3245`,
`e699b868f6c1a1c4081d0047064fd5ab7be812d515244aeab8357e128e282dad` and
`e5a6af8c48cf7868210e9defbb5cbf365ca559d693482279609faacdcefe0122`.
The attribution manifest selects these actual first-party production files for
Linux, Darwin and Windows on amd64 and arm64. Tests receive no size credit.
The unchanged size gate counts 1,209 effective Rust lines against 474 Go lines,
including the adapter and the three verified production files.

| Original surface | Delivered surface | Effects and contract |
| --- | --- | --- |
| `ExecOptions` | `runner::ExecOptions` | Directory, command, stdout/stderr, stdin, extra environment, history, trigger, retention, output limit, warnings, OnStart and grace are retained. Raw command/environment values use `OsString`; history text uses byte-preserving `GoString`. |
| `defaultGrace` | `DEFAULT_GRACE` | Ten seconds; zero in native options selects the default. Rust's `Duration` cannot represent a negative Go duration. |
| `Runner`, `NewRunner` | `Runner`, `Runner::new` | Borrow the actual authorization store; no fixture store replaces production decisions. |
| `Runner.Exec` | `Runner::exec` | Resolve the directory, start recording and invoke OnStart, authorize, run, finish/reject and prune. History start/finish/prune failures never prevent task execution and are joined after execution. Refused invocations are recorded. |
| `Runner.prepare` | `prepare`, `command_from_snapshot` | Inspect once and parse the exact authorized bytes. Preserve authorization diagnostics, shell selection, working directory, inherited/file/extra environment precedence, forced PWD and CRON_PERSON paths. Extra SHELL changes the child environment without selecting a different program. |
| `authorized` test hook | Private snapshot regression | The mutable Go test hook is omitted from the native API. The regression inspects an authorized snapshot, replaces the file and executes preparation from the retained bytes through the real process runner. |
| `defaultWriter` | Default writer selection in `run_group` | Missing output writers use native stdout/stderr; missing input inherits stdin. Provided input is a borrowed asynchronous reader. |
| `passthroughWriter`, `Write` | `pump` and shared `Output` locks | Recording receives every copied byte. Caller output becomes best effort after its first failure when recording exists. Without recording, copy errors remain typed IO failures. The same output handle can serialize both streams. |
| `runGroup` | `run_group`, `Prepared`, `Context` | Spawn the real shell, copy owned pipes, preserve exit/error priority, cancel the whole group, wait grace before KILL, and bound output draining. A scheduled KILL completes even after the shell leader and its pipes exit early. Dropping execution kills the owned group. |
| `prune` | `prune` | Call actual history retention after completion or refusal, prefix and join failures. |
| Unix `taskGroup`, `prepareGroup`, `attachGroup` | Unix `process::Group::{prepare,attach}` | Create a native process group before exec and retain its leader's group identifier. |
| Unix `terminate`, `kill`, `signal`, `close` | Unix `Group::{terminate,kill,signal,close}`, Drop | Negative-group TERM/KILL reaches descendants. Close deactivates ownership; abnormal drop kills. No PID existence probe determines run liveness. |
| Windows `taskGroup`, `prepareGroup`, `attachGroup` | Windows `Group::{prepare,attach}` | CREATE_NEW_PROCESS_GROUP, an owned Job Object, OpenProcess and AssignProcessToJobObject follow the source primitives. |
| Windows `terminate`, `kill`, `close` | Windows `Group::{terminate,kill,close}`, Drop | Ctrl+Break with Job Object termination fallback, forced job termination and explicit close/error propagation. The handle remains owned through pending escalation. |

`Error::error_bytes` preserves raw diagnostics; `Cause` retains store, history,
IO, exit, signal and cancellation identity. `exit_code`, `is_cancelled` and the
standard error source expose those distinctions. Display is a text rendering;
callers requiring exact bytes must use `error_bytes`.

Native shell lookup preserves Go's inherited PATH lookup, relative-path guard
and error precedence for missing shells, pre-cancellation and NUL-containing
environment/command data. Unix uses native executable access checks. Windows
uses native PATHEXT/current-directory lookup and file identity. The original
Windows job-assignment timing is retained; Linux compilation is not evidence
that those Windows paths execute correctly.

History liveness comes from `history-rs` and `filelock-rs` OS-held locks. The
OnStart test queries the real running recording while its lock is held. The
runner has no configuration dependency: callers provide configuration warnings
and retention options without making configuration success a prerequisite.

## Genuine reference and approved differences

`Scenario` is a data adapter because the original methods and native handles
are not directly bridgeable. The Go adapter invokes actual `Runner.Exec`, store,
cron parsing and history against real fixture files. The Rust adapter invokes
the real native runner. Neither calculates expected authorization, process or
history decisions. Transport uses hex for raw bytes and reports typed exit and
cancellation observations. Normalization is restricted to fixture roots, task
and run identities, and observed random history staging suffixes.

The corpus has 95 explicit scenarios and 223 tool-generated requests rejected
by the adapter. It covers execution, refusals, changed/missing/invalid snapshots,
raw bytes, environment and stdin, writer failure, pre-cancellation, NUL error
precedence, output limits, history start/finish/prune failures and malformed
transport. It does not claim 318 distinct process lifecycle experiments.

Original behavior was recorded twice before porting. Earlier 312- and 315-case
captures remain in ignored evidence. Both complete 318-case captures before
the cancellation repair and both captures from the verified repaired Go source
are byte-identical, SHA256
`bccc7285278b390a846017ea0e4a7cacff293ae9d6d2d9fbc78f708bc611f182`.
Original values in `cases.jsonl` are unchanged.

The three exact `known-diffs.jsonl` entries concern malformed persisted
authorization JSON with history absent, working or broken. Each identifies
`Scenario`, exact arguments, the observed Rust value and ADR-011's approved
Rust-library authorization-data behavior. They authorize no adapter JSON,
history or runner exception. The repaired history directory-destination rename
case now matches without a difference entry.

Native probing exposed an original cancellation defect: an early-exiting shell
leader stopped scheduled group escalation while its redirected descendant
ignored TERM. The separately repaired Go implementation now waits for KILL
completion before closing the group. The Rust regression and final references
use that verified source checkpoint; there is no cancellation waiver.

## Executed validation

Commands run from the repository root. `TOOL` below means the activated
`/home/alex/.cargo/bin/rust-anything`, version 4.1.0, SHA256
`dfb6b10c826c1393596a498524539d080a98802db5ef4448d4938791f1da31dc`.
The requested version-suffixed executable is absent; the active executable
matches the activation record and [public tool provenance](../tooling/README.md).

| Command/check | Result | Measured wall time |
| --- | --- | --- |
| `TOOL record rust/runner-rs --inputs rust/reference/runner-inputs.jsonl`, twice on repaired source | 318 observations each; identical to both retained complete originals | 1.550 s / 1.383 s |
| `TOOL build rust/runner-rs` | Real release library rebuilt against repaired history and runner contract | 12.634 s |
| `TOOL diff rust/runner-rs --json` | 318/318, exactly three declared differences | 1.452 s |
| `TOOL gate rust/runner-rs --json` | All twelve checks pass, including fmt, strict Clippy, tests, source size, unsafe comments, API and behavior | 3.771 s |
| Default native tests | Twelve tests pass, including the authorized snapshot unit test and 318-case replay | Gate and coverage executions |
| `cargo test --manifest-path rust/runner-rs/Cargo.toml --no-default-features --locked` | Ten native tests pass | 1.166 s |
| Plain all-target Clippy with `--locked -- -D warnings` | Pass | 0.393 s |
| First-party LLVM coverage of final Rust source | 655/717 lines (91.35%); 82/91 functions (90.11%) | 2.675 s wrapper / 2.614 s instrumented work |
| `go test -race -coverprofile=... ./rust/reference/runner ./rust/reference/runner-native ./internal/runner` | Own-package statement coverage 94.4%, 94.1%, 97.5% | 1.724 s |
| Normal `go tool go-test-coverage --config=.testcoverage.yml --profile=...` on that profile | All package thresholds pass; aggregate 253/264 statements (95.8%) | 0.631 s |
| Go vet for those three packages | Pass | 0.114 s |
| `uv run --no-project python rust/reference/runner-native.py` | 131 assertions across actual Go/Rust subprocesses; fixtures removed and children terminated/reaped | 2.223 s |
| `TOOL shadow rust/runner-rs --out ...`, actual old/shadow/new replay | Generated wrapper; 318 calls per mode; original results returned in shadow, exactly three declared mismatches | 0.023 s generation / 1.172 s replay |
| Native consumer with bridge disabled; execute and inspect defined symbols | Actual task executes; no `rust_anything_` or `call_json` symbols; fixture removed | 0.843 s initial build/execution, final execution/symbol check also passes |
| Plain Windows x86_64 and macOS aarch64 `cargo check --locked` | Both compile | 0.170 s / 0.167 s |
| `TOOL bench rust/runner-rs --min-ms 200 --json` | Go 323.25 us; Rust 465.63 us; 0.6942x speedup, therefore Rust is slower | 1.004 s |
| Parent-run `just test`, `just vet`, unchanged `just coverage` | All pass; root checker reports every package >=90%, aggregate 93.2% | 47.415 s / 0.501 s / 59.432 s |

Coverage includes Linux-compiled first-party production and scenario code;
generated bridge/wire files, tests and dependency macro expansions are excluded.
Windows-only code is outside this Linux execution denominator. The retained
final report covers all twelve native tests plus 66 Rust-only subprocess
assertions, including the early-leader regression. Its source hashes still
match the final files. The earlier corrected first-party report was
91.21% lines / 90.11% functions; the final report above includes the native
cancellation correction. No additional instrumentation rebuild is needed.

The benchmark includes fixture creation, store/history IO, transport and process
startup. It demonstrates no application speedup. Native application performance
must be measured after wiring.

## Process evidence and cleanup

The native harness tests TERM completion, forced group KILL, an early-exiting
leader with a redirected TERM-ignoring descendant, successful and failed tasks
with descendants keeping output pipes open, exit status seven, raw environment
bytes, signal diagnostics and a successful TERM trap returning cancellation.
Independent worker runs deliberately fail or receive real SIGTERM; their
finally paths terminate helpers and task groups, reap adopted children and
verify every fixture is removed. Linux subreaper adoption prevents orphaned
zombies from being mistaken for surviving children. The execution wrapper also
reaps invocation-owned descendants and records no remaining children.

The initial ordinary debug dependency closure measured 223.98 MiB. An earlier
all-dependency coverage attempt allocated 312 MiB of transient scratch and did
not provide passing coverage; it was removed after retaining reports. Final
workspace-only instrumentation adds 69.10 MiB transiently, preserves warm
dependency artifacts and ordinary incrementals, and removes its exact owned
instrumentation/profiles after retaining JSON, logs and source fingerprints.

Reviewed cleanup removes completed runner debug build outputs, native consumer
outputs and both generated bridge-driver build directories. It retains the
release library, 75.23 MiB of ordinary incrementals, shared dependencies,
recordings, reports and cleanup receipts. The conservative post-cleanup cache
closure is 210.12 MiB, plus about 5.1 MiB evidence and 1.2 MiB unit files, within
the 300 MiB retained allocation. Native removal receipts observe 157,708,288
and 7,917,568 available-byte increases; regular-file removal observes another
23,728,128 bytes. Concurrent filesystem activity means these are observed free
space changes, not additive ownership estimates. No shared cache is deleted.
The earlier 312 MiB coverage failure is retained as failed evidence, not hidden
by the successful smaller method.

The native probe and consumer binaries are disposable and have been removed;
rebuild `runner-probe` before another local harness execution. No runner-owned
temporary process, fixture or coverage scratch remains. Other workers' scratch
and claims are untouched. There are no commits or pushes from this unit worker.

## Integration prerequisites and platform limits

Consume `runner-rs` with `default-features = false`; its filelock, cronrc,
history and store dependencies also disable bridges. The native API requires
a Tokio runtime with IO/time enabled. Signal handlers should call `Context::cancel`
and await `Runner::exec`; OnStart and output writers retain their documented
ordering. Provided stdin is asynchronous so cancellation can drop its copy
future. App callers map raw error bytes, typed exit codes and configuration
warnings into existing CLI behavior after task completion.

The parent integrates `exec`, manual task runs, foreground child sessions and
detach behavior, configuration warning delivery, CLI exit handling and whole-app
replay. This unit deliberately omits CLI/HTTP handlers, configuration loading,
foreground attachment orchestration, shared maps and CI wiring. The generated
Scenario bridge is characterization machinery, not the native application API.

Linux native execution is established. Cross-compilation establishes type/API
availability only for the two installed targets checked above. Native Darwin
and Windows execution, all six declared release targets, Windows Job Object
assignment/console behavior and shell lookup diagnostics, and application-level
detach/output inheritance still require parent acceptance. Forced native close
failures and every possible shell lookup/filesystem race are not exhaustively
characterized by this unit. No native Windows/macOS acceptance is claimed.

## Delivered file manifest

All paths below are relative to the repository root. Ignored evidence is kept
separately from source publication.

```text
rust/runner-rs/.gitignore
rust/runner-rs/Cargo.toml
rust/runner-rs/Cargo.lock
rust/runner-rs/README.md
rust/runner-rs/rust-anything.json
rust/runner-rs/source-attribution.json
rust/runner-rs/recorded-from.json
rust/runner-rs/cases.jsonl
rust/runner-rs/known-diffs.jsonl
rust/runner-rs/src/entry.rs
rust/runner-rs/src/lib.rs
rust/runner-rs/src/wire.rs
rust/runner-rs/src/port.rs
rust/runner-rs/src/runner.rs
rust/runner-rs/src/process.rs
rust/runner-rs/src/windows_shell.rs
rust/runner-rs/go/go.mod
rust/runner-rs/go/runnerreference.go
rust/runner-rs/go/shadow/runnerreference.go
rust/runner-rs/tests/native.rs
rust/runner-rs/tests/support/probe.rs
rust/runner-rs/tests/support/snapshot.rs
rust/reference/runner/runner.go
rust/reference/runner/runner_test.go
rust/reference/runner-native/main.go
rust/reference/runner-native/main_test.go
rust/reference/runner-native.py
rust/reference/runner-inputs.py
rust/reference/runner-inputs.jsonl
rust/units/runner.md
```

Ignored `.state/runner-unit-*` evidence retains repeated original captures,
exact argv/timings, final source coverage JSON/fingerprints, native and shadow
logs, gate/diff/benchmark results, disk inventories and the native consumer
source. Unique cleanup manifests/receipts record reviewed removal identities.
Parent root-validation receipts supersede the earlier aggregate check failure.
