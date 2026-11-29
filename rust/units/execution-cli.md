---
created_on: 2026-11-29 11:45
last_modified: 2026-11-29 11:45
status: current
---

# Native recorded execution CLI boundary

This is source preparation for the application integrator. The native `exec`
boundary and real process tests are written. They are not compiled or executed,
and no parity, coverage, platform, performance or application acceptance is
claimed. Parent wiring, hosted validation and final terminal evidence remain.

## Delivered paths

| Path | Responsibility |
| --- | --- |
| `rust/app/src/units/execution.rs` | Native argument consumption, configuration fallback, signal registration, run-ID publication, actual runner invocation, error joining and typed exit propagation. |
| `rust/app/tests/execution.rs` | Fresh Go/native process comparisons, persisted effects and lifecycle checks. |
| `rust/units/execution-cli.md` | Source/effect inventory, integration contract and remaining acceptance. |

No existing application, library, parser, manifest, dependency, generated map,
recording or shared output file is edited by this unit. Private ownership,
source hashes and source-check receipts are retained separately under `.state/`.

## Original surface and effects

The reference is `cmd/cron-person/exec.go`, with root path/configuration helpers
in `root.go`, `runHistory` in `history.go`, error display/status selection in
`main.go`, and the actual `internal/runner`, `internal/history`, `internal/store`
and `internal/config` implementations. Existing execution tests and attachment
code provide the application context. Existing library gates remain separate
from application acceptance.

| Original surface | Native boundary | Preserved contract |
| --- | --- | --- |
| `newExecCommand` | `execute` plus parent Clap parser | At least directory/command; remove a first literal command `--`; join command arguments with single spaces without adding shell quotes. Hidden trigger defaults to `cron`; only `cron` and `manual` are valid. |
| `getStore` / `getStorePath` | `cli::get_store` | Resolve and load the actual authorization store before resolving the target or configuration. A store failure stops execution. |
| `filepath.Abs(dir)` | `store::absolute` | Lexical native path resolution with raw Unix argument bytes and contextual errors. |
| `loadConfig` / `config.Default` | `cli::config_path`, `config::load`, `Config::default` | Missing config uses defaults. Invalid/unreadable config does not prevent execution; its error is recorded as an initial warning. Manual runs print the warning before signal registration; cron runs keep it in history only. |
| `signal.Notify` / `signal.NotifyContext` | Tokio signal streams plus `runner::Context` | Observe Unix SIGPIPE during capture. SIGINT/SIGTERM/SIGHUP cancel through the actual runner; retain the runner future until group escalation, draining and metadata completion finish. Windows listens for CtrlC/close/logoff/shutdown; native acceptance remains unproven. |
| `runner.ExecOptions` | Native `runner::ExecOptions` | Pass absolute directory, joined command, actual history log, trigger, retention limits, per-run byte limit and initial warnings. Stdin inherits the real handle; the runner writes real stdout/stderr and owns process groups, shell/environment preparation and capture. |
| `runHistory` | `history::new(history::dir_for_store(store.path()))` | History is relative to the absolute authorization-store path, not the current directory or the config file. Refused attempts are recorded by the real runner. |
| `reportRunID` | `report_run_id` | Open an existing path write-only with truncation, never create it; ignore missing path. Publish before execution via `on_start`. Preserve open/write/short-write/close failures using native `LockFile::from_file` and fallible `close`. Windows permits read/write sharing without delete sharing. |
| `errors.Join(runnerError, idError)` | `recorded` / `Failure` | Report runner/history/pruning failures before run-ID errors. Run-ID failure never skips the task. Typed process status survives the join; it is not parsed from diagnostics. |
| `exitCode` / error rendering | `Failure::runner`, shared `output::report_error` | Actual exit status passes through; signals use `128+signal`; other errors use one. Windows DWORD statuses above 255 use `process::exit` after runtime teardown because `ExitCode::from` accepts only a byte. Shared output keeps the existing human/agent prefixes and home folding. |

Execution reads authorization/configuration and the approved `.cronrc` snapshot,
creates and finalizes history files and OS-held locks, may remove eligible old
history according to configured retention, launches the configured shell in the
target directory with the approved environment, consumes stdin, and forwards
stdout/stderr. It may truncate/write an existing run-ID file. It never installs a
system crontab, approves a directory, edits `.cronrc`, creates a missing run-ID
file, invokes the original runtime, or changes the installed binary.

The existing runner owns authorization consistency, refusal text, process group
cleanup, stream errors, recording failures and pruning. This application layer
does not reproduce those implementations or bypass their native APIs.

## Parent integration contract

Add the module and route supported `exec` matches to
`execution::run(&clap::ArgMatches) -> std::process::ExitCode`.

Clap matches must define `args` as `OsString` values matching the actual Go
parser's positional arguments; `trigger` as an `OsString` value defaulting to
`cron`; and `run-id-file` as an `OsString` value defaulting to empty. Keep the two
flags hidden. Existing global `store` and `config` matches must be inherited.
The unit expects those IDs to exist and does not implement a parallel flag
parser. Preserve pflag/Clap delimiter and interspersed-flag behavior through the
parent's genuine application corpus, including repeated flags and command flags.

The application needs `runner-rs = { path = "../runner-rs", default-features =
false }` and direct access to the already-pinned Tokio 1.54.1 runtime/macros and
signal APIs. The runner already enables `rt`, `process`, `io-util`, `time`, `sync`
and `macros`; the app must additionally enable `signal`. The worker adds no
dependency or feature itself. No new third-party library is proposed.

The parent's unit kill switch and generated `rust-anything` dispatch metadata
must be reconciled together. The native unit itself has no original-runtime
fallback. Integration tests clear both prospective execution kill-switch names
and require the fallback log to stay empty.

Manual `task run` attachment remains separate. The original attachment layer
starts a recorder in its own session, forwards streams, uses the run-ID file,
handles terminal foreground/detach decisions, and returns the recorder status.
It must consume this boundary rather than replace attachment with foreground
direct execution.

## Prepared process checks

`EXECUTION_GO_REFERENCE` selects the genuine original binary. Without it the
tests use the established repository `bin/cron-person-go-reference` path. They
never build Go or Rust themselves and never substitute a self-oracle. A missing
reference is a failure. The hosted controller must build the actual checkout's
Go application and retain its source/binary provenance before running them.

The ten portable tests cover environment/cwd, default trigger, human/agent
diagnostics, nonzero child status, authorization/change/missing/orphan/invalid
snapshot refusals, config fallback, manual-only warnings, run-ID publication
before the task, missing ID files, reporting failure after a successful/failed
task, invalid arguments without history, argument joining, binary stdin,
per-run output truncation, retention enabled/disabled, and history failure after
actual task execution. Windows fixtures use the system PowerShell as the
configured shell; that runtime still needs native qualification.

Four Unix tests cover raw command execution/task identity and raw directory
refusal diagnostics, child signal status, cancellation through INT/TERM/HUP
with early shell-leader exit and a redirected TERM-ignoring descendant, and
capture completion after stdout has no reader. The signal fixture uses only
shell builtins, bounded waits, owned PID cleanup and Linux subreaper/waitpid
cleanup. macOS reports filesystem rejection of invalid byte paths explicitly
while retaining the raw-command probe.

Paired assertions compare stdout, stderr, status, deterministic persisted run
fields and captured bytes. Random run IDs and timestamps are checked for
presence/completion rather than declared equal. They do not replace two fresh
original recordings, genuine replay/gate/shadow, or the full CLI corpus.

## Validation and remaining acceptance

Only Rust formatting/grammar parsing and source inspection are authorized in
this allocation. `rustfmt --edition 2024 --check` passes for the two new Rust
files. This establishes formatting and syntax parsing, not name/type/borrow
checking. No Cargo compilation, test, Clippy, instrumentation, benchmark, build
cache deletion or workflow dispatch is performed. Source/test/evidence files
are the only attributable growth; no process fixture or compiled artifact is
created locally.

Parent integration must compile both platform branches, run strict Clippy and
these real process tests against fresh Go originals, repair any compiler or
behavioral failures, record genuine application replay with no hidden native
fallbacks, and measure first-party coverage under the existing thresholds.
Native Linux/macOS/Windows x64/ARM64 execution is pending; Windows console
cancellation and full DWORD exit status particularly require actual native
evidence. Exceptional close/short-write failure injection and runtime/signal
registration resource failures remain unexecuted.

The retained terminal baseline is under `.state/rust-ui-baseline`. No new
rendered application exists from this source-only work. Parent final terminal
captures and independent blind review remain required. No unit acceptance,
publication, installation, default-build cutover or release is asserted.
