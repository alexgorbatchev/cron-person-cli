---
created_on: 2026-11-29 12:25
last_modified: 2026-11-29 15:55
status: current
---

# Manual task attachment

Native task attachment is integrated and published in the assembled application.
Actual Linux integration tests pass; native application R2 reaches macOS and
Windows compilation/tests and exposes platform fixture and diagnostic defects.
Their reviewed repair is published in `f3d27ad` for fresh hosted validation.
Six-host behavior and assembled coverage remain incomplete. Local Rust execution
is paused under the aggregate 5,000,000,000-byte ceiling.

## Initial source handoff and ownership

The worker owns exactly these five new project files:

| Path | Purpose |
| --- | --- |
| `rust/app/src/units/attachment.rs` | Native task-run boundary, recorder launch, relays, confirmation/detach state machine, run-ID lifetime. |
| `rust/app/src/units/attachment/input.rs` | Cancellable native terminal input and recoverable terminal EOF. |
| `rust/app/src/units/attachment/platform.rs` | Recorder session/group isolation, native signals, typed recorder status. |
| `rust/app/tests/attachment.rs` | Eleven real subprocess/PTY integration tests with an actual Go reference. |
| `rust/units/attachment-cli.md` | This source/effect inventory and acceptance handoff. |

Parent owns the app parser, manifest, dispatch, executable integration,
whole-application records/gates, native hosts and final terminal screenshots and
blind review. The existing Go recordings, reference source, waivers, other
workers' source, caches and normal incremental artifacts are unchanged by this
unit. No worker commits, pushes or workflow dispatches occurred.

Ignored worker evidence includes the uniquely named session record,
characterization script and original observations, source-audit script/report,
and checkpoint. The private audit lists their exact paths, actual sizes,
allocations and hashes.
The claimed ticket and session identity are retained only in private evidence
and the private ticket, rather than in this public unit ledger.

## Original interfaces and effects

The source of truth is the current `cmd/cron-person/attach.go`,
`attach_unix.go`, `attach_windows.go` and `newTaskRunCommand` in `task.go`.
Its characterization tests are `attach_test.go`, `attach_helpers_test.go`,
`attach_windows_test.go`, plus the recorder contracts in `exec.go` and
`internal/runner`/`internal/history`. Source hashes are pinned in the private
audit. These are actual implementations, not adapter source credit.

| Original surface | Delivered native behavior and side effects |
| --- | --- |
| `newTaskRunCommand` / `runAttached` | `attachment::run(&ArgMatches) -> ExitCode` consumes OsString positional `args`: directory followed by command words, joined with one ASCII space. Resolve the native store, configuration path, absolute directory and current Rust executable, in that order. No Go production fallback. |
| Run-ID setup and cleanup | Secure invocation-owned `cron-person-run-*.id` file in the system temp directory, mode 0600 on Unix, exclusive creation, fallible close before spawning, owned removal on ordinary returns. Preserve native error/path bytes and `creating run ID file:` context. |
| Recorder invocation | Spawn the actual current Rust executable with explicit absolute `--store` and `--config`, then `exec --trigger manual --run-id-file <path> <absolute-dir> -- <single-command>`. The native exec/runner/history units authorize and record every invocation, including refusal and configuration/history failures. |
| `recorderProcAttr` | Unix `setsid()` in an async-signal-safe pre-exec callback. Windows `CREATE_NEW_PROCESS_GROUP`. The recorder has no controlling-terminal attachment to the foreground command. |
| Nonterminal stdin | Hand the actual inherited stdin file/pipe to the recorder unchanged. Binary bytes and EOF pass through without text conversion. |
| Interactive stdin / `readInput` | Read terminal chunks of up to 4096 bytes; one EOF closes forwarded task input while the terminal remains readable; two consecutive EOFs or a nonrecoverable error disable terminal input. Input after the first EOF may still answer a subsequent confirmation prompt. |
| `forwardInput` | Bounded 64-chunk writer queue and at most one pending chunk. Async pipe writes preserve complete input; once broken, queued input drains without turning a caller-input failure into a task failure. Signal selection stays active while the task is not reading. The owned writer is stopped and its pipe closed before detach/return. |
| `serialWriter` / output relays | Separate actual stdout/stderr pipes. Async raw-byte relay writes and flushes share one mutex. Wait for both EOFs on ordinary child exit. Caller write failures retain Go's best-effort relay contract; actual foreground stdout/stderr EPIPE propagates SIGPIPE on Unix. Capture is owned by the separate recorder. |
| `attachedRun` confirmation | First interactive Ctrl+C prints exactly `\nAlso terminate the task? [y/N] `. Whitespace-trimmed, case-insensitive `y`/`yes` terminates. A second interrupt terminates without prompting again. Other answers, empty answers or prompt EOF detach successfully. Natural recorder exit during a prompt prints a final newline. |
| Direct cancellation | Noninteractive interrupt, SIGTERM and SIGHUP request recorder cancellation without a prompt. Unix sends SIGTERM to the recorder PID, never directly to its group. Windows sends Ctrl+Break to the recorder group. The recorder performs graceful task-group cancellation, pending escalation and history finalization; attachment waits for its result. |
| `detached` | Close foreground input/output relay pipes, release the foreground input reader, leave the recorder alive, read and trim its published run ID. Agent output is `detached: true` and `run_id: <id>`. Human output retains the history/log guidance, including the empty-ID fallback when recording cannot start. |
| `recorderResult` | Successful recorder exit returns 0. A normal nonzero child status passes through silently, avoiding duplicate diagnostics. A signaled recorder reports `task recorder failed: signal: <Go platform signal name>` and returns 128+signal. Native Windows exit codes retain all 32 bits. Other wait errors retain their context and return 1. |
| Start and control errors | Resolve errors precede spawning. Spawn failures use `starting task recorder:`; cancellation failures use `terminating task:` and continue waiting. There is no public dependency injection or test-only production access. |

Terminal input uses Unix `AsyncFd` on an owned duplicate, temporarily enables
O_NONBLOCK and restores the original file-description flags before closing.
Windows owns a synchronous console reader thread; closing its receiver releases
a blocked queue send, and repeated `CancelSynchronousIo` covers the race between
the stop check and the next read before joining. Native Windows execution must
prove this cleanup path; source inspection is not evidence that it works.

The two child modules keep OS-specific input ownership and signal/status rules
out of the command state machine. Tokio runtime, process, I/O, signal and channel
primitives and the existing tempfile dependency provide their implementation.

## Parent integration

The public entry point is `attachment::run(&clap::ArgMatches) -> ExitCode`.
The parser must preserve OsString `args`, pass the inherited global store/config
values, and distinguish `task run` before inspection dispatch. Flags remain
interspersed until the actual `--` delimiter, matching Cobra. The attachment
module never invokes `original::run` or the Go reference. Parent's optional
whole-app routing switch is `RUST_ANYTHING_UNIT_ATTACHMENT`.

Parent source integration was observed: the `task run` dispatch calls the native
entry point, runtime tempfile is declared, and Tokio features are `rt`, `process`,
`io-util`, `io-std`, `net`, `time`, `sync`, `macros`, `signal`. `net` enables
Unix AsyncFd. The app already uses libc on Unix and windows-sys 0.61.2 with
Console, Threading and IO features on Windows. No worker manifest edit or new
dependency installation occurred.

An integration defect was identified and corrected by the parent in the native
exec unit: Windows must subscribe to `tokio::signal::windows::ctrl_break()`.
Go maps both console Ctrl+C and Ctrl+Break to os.Interrupt. Sending the original
attachment event to a recorder without that listener would bypass graceful
cancellation and final history. This repair is source-prepared, not validated
by Windows execution here.

## Prepared hosted contracts

All eleven tests are external integration tests executing the actual binaries:

1. Command-word joining, .cronrc environment/cwd, manual trigger, normal exit
   codes 0/3/47, and no duplicate recorder diagnostic.
2. Actual nonterminal file and pipe stdin, binary/NUL bytes, stdout/stderr and
   recorded output. Per-stream ordering is compared; cross-stream scheduling
   order is not assigned a deterministic contract it does not have.
3. Authorization refusal and invalid configuration defaulting, including
   final history and caller status/diagnostics.
4. Real Unix PTY Ctrl+C, y/YES and repeated interrupt; verify recorder session
   isolation, final failed history and signal status.
5. Real PTY n/empty/EOF detach in human and agent modes; verify the actual run
   ID, live OS-held recording lock and post-foreground capture/final success.
6. Real terminal line input and first Ctrl+D, recovered input, prompt and detach.
7. Nonterminal SIGINT and terminal SIGTERM/SIGHUP cancellation without a prompt.
8. External SIGKILL of the recorder with signal context/status and history
   interruption derived from its released lock.
9. Recorder naturally finishing while the confirmation prompt is open.
10. Recording unavailable: empty-ID detach guidance, task continuation and
    bounded completion/reaping.
11. A shell that exits on TERM with a redirected TERM-ignoring descendant:
    attachment must wait for the recorder's pending default-grace KILL.

Tests require `ATTACHMENT_GO_REFERENCE` or `EXECUTION_GO_REFERENCE` pointing to
a fresh current native Go executable. A missing reference is a failure, not a
skip or self-oracle. The parent hosted controller already sets the latter.
The native fallback log must exist and remain empty. Fixtures bound discovery
with a root `.cronrc`; setup failures propagate. Each subprocess has a 30-second
deadline. PTY stimuli are actual terminal control bytes, not injected signal
channels or mocked recorder replies. Unix failure cleanup targets only fixture
PID/group files, and Linux adopts/reaps owned detached children and descendants.
Default cancellation grace is genuinely ten seconds, so cancellation cases take
that time for each original/native pair. Tests must not shorten that contract.

The first three tests are portable; eight PTY/signal/process-group tests are
Unix-specific. Additional Windows contracts now use actual isolated consoles,
Ctrl+Break delivery and checked process groups: foreground execution, attachment
cancellation and dashboard shutdown each require an explicit passing result.
The owned job fixture also requires bounded descendant cleanup. A passing
ordinary pipe test cannot establish console behavior, and the controller does
not accept silent skips.

## Initial source-only checks and retained evidence

`rustfmt --edition 2024` passed for the four Rust files. The final audit runs
`rustfmt --check` and whitespace/source-inventory checks and records their exact
durations. This is formatting/source validation only. No local Cargo build,
test, Clippy, coverage or benchmark ran, and no runtime parity is asserted.

`uv run --no-project python <private-characterization-script>` executed
seven genuine Go cases against the retained current Go1.26.11 reference. Its
SHA256 is `7a453933e6c2220d46d264ff483a45566e1e250b0b01cd06e2bbb9f6c53f2bc9`;
the parent-owned provenance pins source revision
`26aab1ebe3225a92dac73fc9715388487813b6eb` and matching attachment source hashes.
The binary was neither changed nor removed. Its absolute path and full original
observations remain private in `go-observations.json`.

The Go cases passed: binary stdin/exit 3, exit 47, actual terminal yes/repeated
Ctrl+C, and n/empty/EOF detach with a real run ID, live recorder, successful final
history and `[out] readyfinished\n` after the foreground exited. `termctrl 1.2.1`
provided owned PTYs; visible readiness and prompt text were read before sending
the next input. These protocol observations are not screenshot/UI acceptance.
Aggregate characterization duration was not sampled. An initial ten-second
wait expired at the real default ten-second cancellation grace; the bounded
wait was corrected to thirty seconds, then all seven cases passed. No reference
behavior or application timeout was changed. All owned fixtures, task processes,
termctrl sessions and adopted descendants were stopped/reaped/removed.

## Current assembled validation

[Independent Linux coverage R1](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46324738578)
at `a239bec` runs the complete attachment target successfully with the fresh Go
reference. Its full application remains failed on history timezone and coverage
accounting, so these process results do not establish complete coverage.

[Native application R2](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46323897019)
exposes a Darwin `openpty` pointer-type mismatch and Windows fixture assumptions.
The published repair copies the supplied Go reference bytes to an owned `.exe`
path so its recorder can re-execute, preserves Go's task-exit precedence for the
held PowerShell cancellation task, and requires actual listener refusal after
dashboard shutdown. Timeout never counts as listener closure. Exact paired
output/status/history, readiness and process/job cleanup assertions remain.
[R3](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46325811995)
validates that source. Whole-app replay/gates, native platform acceptance,
coverage and final lift remain required; original observations are unchanged.
