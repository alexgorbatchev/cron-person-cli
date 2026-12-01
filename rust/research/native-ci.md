---
created_on: 2026-11-28 08:02
last_modified: 2026-11-30 19:15
status: current
---

# Native migration verification

This runbook is for reviewers and the migration owner running the published Rust
foundations against the real Go implementation. The manual
[`rust-migration.yml`](../../.github/workflows/rust-migration.yml) workflow covers
display, filelock, hook, crontab, development bootstrap, cronrc, config, history,
store, runner, hook-export and crontab-sync. The normal Go CI and
release workflows retain their existing triggers and checks.

The `native_unit=crontab` input selects only crontab formatting, default/plain
tests, strict Clippy, fresh Go/Rust process contracts and compilation on all six
hosts. The default `all` selection preserves the complete library matrix.

## Fresh crontab recording and Linux gate

Dispatch [`rust-linux-qualification.yml`](../../.github/workflows/rust-linux-qualification.yml)
with `unit=crontab` for the focused Linux lane. It reproduces the reviewed
migration tool with the managed-reference extension, then records every frozen
crontab call twice. Order and duplicate calls are preserved; both resulting
recordings must match the complete frozen observation bytes exactly. Partial
recordings and provenance remain available when recording fails. Timeout logs
retain partial stdout/stderr after bounded process cleanup, and evidence uploads
run on cancellation whenever evidence files exist.

After recording passes, the unchanged migration gate checks the candidate and
its attributed source closure. Fresh diff, generated old/shadow/new replay and
the bridge benchmark follow a passing gate. The existing first-party coverage
check runs independently after fixture preparation, so a gate failure does not
discard coverage evidence. These results do not substitute for the six native
hosts or application acceptance.

Crontab's source inventory pins the original implementation and the selected Go
1.26.11 process, Windows lookup and launch dependencies. The tool validates each
dependency against the declared target's actual Go graph and counts the full
local Rust dependency closure, including tests and examples, under the unchanged
three-times-plus-50 limit. Static graph membership establishes source accounting;
it does not establish behavior. The bridge's `Process` function is Unix-only, so
Windows acceptance requires the separate `NativeSystem` contracts and real
process tests on both Windows architectures.

The SDK benchmark times actual drivers but discards their returned values and
errors. Its timing result adds no parity evidence to the fresh diff and shadow
checks, and is not a whole-application performance measurement.

## Managed dashboard reference qualification

The dispatcher input `managed_reference_qualification_only=true` selects
[`rust-managed-reference-qualification.yml`](../../.github/workflows/rust-managed-reference-qualification.yml)
and takes precedence over all other lanes. It reproduces the pinned migration
tool with the base attribution patch plus the separate managed-reference patch;
the installed tool and ordinary qualification consumers stay unchanged.

The controller copies the dashboard crate into an invocation-owned sibling,
preserves its published recordings and provenance, and records all 140 original
inputs twice through the tool-owned pure-Go build/lease. The recordings must be
byte-identical. The actual original adapter then observes a freshly built
ordinary cgo-enabled Go control and must match every reply exactly. Both Go
builds also replay the unchanged 337-request HTTP corpus. Missing or reordered
replies, a behavior difference or a missing receipt fails qualification.

The staged candidate then runs the genuine build, diff, unchanged gate and
generated Go shadow wrapper in old/shadow/new modes. Shadow must execute all 140
calls with zero mismatches. The benchmark measures only the fixture boundary.
Actual receipts, originals, tool/source identities and command failures are
retained. This Linux lane does not qualify native SDK provenance, managed cgo,
other native hosts, application cutover or a tagged release. No original SDK
recording is overwritten, and no new behavior difference is accepted.

## Standalone release verifier qualification

The dispatcher input `verifier_qualification_only=true` selects
[`rust-verifier-qualification.yml`](../../.github/workflows/rust-verifier-qualification.yml)
on native Linux x64, after the managed-reference selection in precedence. This is an
isolated qualification candidate; ordinary release verification remains Go.
The [`verifier-qualification.py`](../reference/verifier-qualification.py)
controller retains the first generated lockfile before compiling, verifies
Cargo's actual three executable paths and manifests, and runs strict Clippy,
native tests and two fresh Go reference recordings followed by native replay.
All 256 inputs and replies must be present and ordered. Original instability,
candidate differences and stale provenance remain failures; no decoder or
error-order exception is inferred from a pending decision.

Actual transport timeout/cancellation retains raw stdout/stderr and incremental
observations, gives the nested replay time to unwind, and records bounded
TERM/KILL/reap cleanup. The workflow uploads every produced failure and lockfile
even if compilation or replay fails. Python transport/controller tests do not
establish Rust behavior. This first compile/replay lane does not replace genuine
migration gates, coverage, shadow/benchmark, six-host execution or actual
twelve-archive verifier acceptance.

## Assembled application on native hosts

The dispatcher input `application_native_only=true` selects
[`rust-application-native.yml`](../../.github/workflows/rust-application-native.yml)
and takes precedence over its other behavior lanes. Verifier qualification and
application coverage and managed-reference qualification have precedence when their inputs are also set. It uses the six native hosts
below and a freshly compiled, fingerprinted Go reference on each host. The
[`application-native.py`](../reference/application-native.py) controller requires
native Python/Rust/Go identities, formats the app, builds it, runs strict
all-target Clippy, and executes every integration target independently. Explicit
fresh-Go help, parser and completion matrices run in addition to ordinary tests.
All command statuses, output, executed test counts and source hashes are retained.
An empty or ignored-only harness cannot count as an executed application suite.
Both Windows hosts also select the attachment tree cleanup regression by its exact
name and require one executed case, covering actual Go/Rust timeout and foreground
termination with live recorder, task and descendant processes.
Three additional Windows cases must execute and pass genuine Ctrl-Break cancellation
for direct execution, dashboard listener/process shutdown and nonterminal task-run
recording. Each worker owns a separate console and signals only a checked nonzero
process group; success requires natural process/job exit before cleanup. Failure
retains the owned fixture roots. These cases do not qualify ConPTY prompting or detach.

Linux ARM64 runs these application tests using the actual native compiler and its
self-contained musl target, bundled linker and CRT; it does not install a foreign
C toolchain or emulate the target. Windows records the hash and actual version of
the same absolute Windows PowerShell executable used by the original process
fixtures. References use the original unversioned build default. The version probe
requires identical output while the candidate's Go path is absent and its fallback
receipt stays empty; ordinary tests separately assert native dispatch. Explicit
migration kill-switch tests remain intentional fallback controls.

The binary unit target exercises locale policy; integration cases remain required.
Existing history and system-crontab
application targets are Unix-only and produce explicit empty-suite records on
Windows; they establish no Windows acceptance. The additional portable history
target executes positive cases on all six hosts and rejects Go fallback.
Windows terminal and remaining process contracts still require their actual native evidence.
This lane retains enabled failures, including the custom timezone regression.
It does not replace the separate Linux 556-case CLI recording, genuine library
gates/coverage, release archive checks, real Debian cron scenario or UI review.

## Assembled application coverage

The dispatcher input `application_coverage_only=true` selects
[`rust-application-coverage.yml`](../../.github/workflows/rust-application-coverage.yml)
workflow and measures the Linux application itself. This route also works before
GitHub registers the new workflow on the default branch. Its controller inventories every
Rust file under `rust/app/src`, including the entry point, nested dispatch and Go
fallback implementation. Every file must have reconstructable LLVM mappings;
dependency coverage cannot increase the application's percentage. Both line and
function coverage must reach 90%. Build scripts remain outside this linked
application denominator, and libraries retain their separate unchanged gates.

The instrumented executable, all application test objects, the full unfiltered
test suite, fresh Go CLI and HTTP comparisons, and a real task with stdin,
environment and persisted history contribute execution profiles. A failed suite
remains a failure while coverage collection continues. The job retains the full
LLVM export, source identities, denominator and every raw child profile, including
empty or corrupt profiles. Controller contracts validate accounting and process
cleanup; they establish no Rust behavior or coverage acceptance themselves.

## Dashboard candidate

The dispatch input `dashboard_qualification_only=true` selects the reusable
[`rust-dashboard-qualification.yml`](../../.github/workflows/rust-dashboard-qualification.yml)
workflow. Application qualification takes precedence when both inputs are set;
dashboard qualification precedes library qualification. The dashboard job builds
the current Go CLI, runs the original 337-request HTTP corpus against it and both
native Rust feature modes, and checks default/plain tests, strict Clippy and
first-party coverage at 90% of lines and functions. Instrumented replay contributes
real listener coverage. Reports and source/build identities are retained.

The replay tool is reproduced from the same pinned source and reviewed patch as
library qualification. If that job fails, independent dashboard checks still run
and the missing replay prerequisite fails explicitly. Original HTTP inputs and
reports are copied into invocation-owned scratch; repository corpora remain
unchanged. This workflow establishes neither the managed Go reference's native
SDK provenance nor the separate genuine bridge gate, application/UI acceptance
or native macOS/Windows behavior.

## Native hosts

GitHub-hosted Linux, macOS and Windows supply native runners on both architectures.
The following mapping is checked against the [official GitHub runner table](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
and [Rust platform support](https://doc.rust-lang.org/stable/rustc/platform-support.html)
on 2026-11-28:

| GitHub runner | OS / architecture | Go | Rust host and target |
| --- | --- | --- | --- |
| `ubuntu-24.04` | Linux x64 | `linux/amd64` | `x86_64-unknown-linux-gnu` |
| `ubuntu-24.04-arm` | Linux ARM64 | `linux/arm64` | `aarch64-unknown-linux-gnu` |
| `macos-15-intel` | macOS Intel x64 | `darwin/amd64` | `x86_64-apple-darwin` |
| `macos-15` | macOS ARM64 | `darwin/arm64` | `aarch64-apple-darwin` |
| `windows-2025` | Windows x64 | `windows/amd64` | `x86_64-pc-windows-msvc` |
| `windows-11-arm` | Windows ARM64 | `windows/arm64` | `aarch64-pc-windows-msvc` |

Rust 1.100.0 matches the crate manifests. The Intel macOS target is currently
Tier 2 with host tools; the other five are Tier 1 with host tools. Each job installs
the [host-qualified toolchain](https://rust-lang.github.io/rustup/concepts/toolchains.html)
and selects it through [`RUSTUP_TOOLCHAIN`](https://rust-lang.github.io/rustup/overrides.html).
The controller checks Python's architecture, `RUNNER_ARCH`, the `rustc` host and
Go's host/build OS and architecture before every phase. No target override or
emulated host can satisfy that identity check. Native execution of the behavior
contracts is required independently of successful compilation.

## What runs

Each host fetches locked dependencies, builds invocation-owned Go fixture
executables, checks formatting and strict all-target Clippy, and tests both
default features and `--no-default-features`. The native Go CLI and twelve Rust
libraries, available binaries and examples compile on every host. There is no
Rust application release in this scope.

[`native-ci.py`](../reference/native-ci.py) reads existing corpus inputs and
discards stored expected results. A genuine Go subprocess supplies fresh native
observations. Candidate bridge calls run in a separate Python subprocess; plain
feature examples invoke the Rust APIs directly. Reply counts and exact values,
including errors, must agree. A crash, hang or nonzero probe exit fails the job.
Controller tests also verify that altered results, missing replies and host
mismatches fail, a timed-out process is killed and reaped, and Unicode replies
use UTF-8 even when the inherited Python pipe encoding differs.

The added corpora retain all 6,490 original inputs: cronrc 878, config 892,
history 3,971, store 93, runner 318, hook-export 104 and crontab-sync 234. Every
input is sent to fresh Go, including Windows inputs whose Unix process operations
can fail. Such differences remain failures rather than being filtered into
acceptance. JSONL decoding splits only LF; Unicode separators inside JSON string
values remain intact. The Go transport records the real cron-description panic
as a per-request observation and continues with the next input.

Known differences match only the exact function, arguments and Rust observation
in each published `known-diffs.jsonl`. The additional
[`native-ci-known-diffs.jsonl`](../reference/native-ci-known-diffs.jsonl) entries
also require the exact native OS and unit. Each result retains the native Go value,
the Rust value and the existing approval reason. Reports count exact matches,
approved differences and unapproved mismatches separately. Authorization-data
exceptions apply only to their exact published cases under ADR-011; named-zone
lookup exceptions remain limited to ADR-012. No new exception or normalization
changes the corpus or migration gates.

| Unit | Executed behavior |
| --- | --- |
| Display | Byte-preserving path/error formatting, native home environment handling, Windows drive, slash, UNC and extended path inputs. Both bridge and direct native API are compared. |
| Filelock | Fresh scenario errors plus real Go/Rust holder/waiter interoperability in all four language pairings. Blocking, contention, unlock, close, exit, kill, inheritance, retained files and Windows byte-range/share behavior run through the existing native harness under both feature modes. |
| Hook | String and byte generation compared to Go under both features. Existing shell execution tests run on Unix and explicitly skip shells absent from the image. |
| Crontab | Text transformation bytes under both features. On Unix, fresh Go/Rust process corpus comparisons cover fake crontab argv, installed bytes, lookup, failures, diagnostics and signals; direct native tests exercise pipe pressure and process behavior with both features. Candidate Windows tests exercise real PE children, PATHEXT lookup, implicit-current-directory refusal, same-file hard links, stdin and typed process failures. These additions require a passing native run. |
| Bootstrap | Native compiled fake executables replace shell scripts for cross-platform lookup, malformed executables, argv/Unicode, cwd, missing executables, empty commands, failing status, bounded stderr and registration effects under both features. Windows adds PATHEXT and implicit-current-directory/ErrDot cases. On Unix, the default-feature corpus is also replayed against fresh Go and Rust executables, including the actual main. Native Unix tests cover signals, deterministically closed pipes, inherited environment bytes and filesystem support for non-UTF-8 paths. |
| Cronrc | Full fresh bridge and direct API corpus in both feature modes, plus native parser, bytes, discovery and description tests. |
| Config | Full fresh bridge and direct configuration adapter corpus in both feature modes, plus configuration integration tests. |
| History | Full fresh bridge corpus with default features; genuine native lifecycle consumer under both modes. Go and Rust read each writer's shared metadata, prove OS-lock liveness, compare tail/follow output and deadlines, finalize and abandon recordings, and compare pruning while preserving the newest run. Existing core tests also run; their Linux-only harness stays Linux-only. |
| Store | Full fresh bridge corpus with default features and genuine fixture adapter in both modes. Native contracts and decoding/I/O tests run everywhere; the existing mixed-process durability/fault harness is Linux-only. |
| Runner | Full fresh bridge corpus with default features. Both modes execute the actual native runner with compiled portable task executables, capture output/history and cancel a task plus descendant. OS-held lease contention/release proves child lifetime. The existing native integration suite remains Unix-only. |
| Hook export | Fresh default-feature scenario corpus and contract tests; both modes also compare direct warning output for unauthorized, approved and changed files with agent and human options. |
| Crontab sync | Fresh default-feature scenario corpus; both modes compare portable preview and authorization fixtures. Existing native system-crontab, locking and process tests run on Unix. Candidate Windows tests exercise sync/uninstall, real PE children and lock failures; native acceptance remains pending. |

The store FFI bridge is tested independently from its genuine native fixture
adapter. Its build script derives the target root from Cargo's `OUT_DIR` and
embeds the debug probe path with the target OS's executable suffix. This repairs
the previously reproduced manifest-relative lookup failure. All 93 actual FFI
requests and the integrated default contract route pass locally with the shared
target directory; native Windows execution remains pending. The controller
does not bypass bridge failures: the separate native route still executes.
A failed bridge or corpus comparison also leaves independent lifecycle/process
contracts enabled; route failures are retained in `UNIT-FEATURE-routes.json`.

The stored bootstrap corpus is an immutable Linux recording. Its Go own-package
test asserts the stored values on Linux; other hosts execute every input twice
and require stable actual Go observations. Native CI independently compares
fresh Go and Rust values for every supported host corpus. Platform-specific
diagnostics and deleted-cwd behavior are not normalized to Linux. Filesystems
that reject invalid UTF-8 names must produce matching native Go/Rust errno;
the remaining process checks execute with valid Unicode names. A rejected path
does not certify successful raw-path execution.

The cronrc corpus follows the same rule: its immutable Linux filesystem results
are asserted only on Linux, while every host compares all inputs with fresh Go.
Raw filename integration tests use Unicode only after Darwin reports its native
invalid-encoding error; they retain their I/O assertions and report that limit.
Store fixtures resolve their temporary root once and normalize its JSON-escaped
spelling, so macOS symlinks and Windows backslashes do not become false results.
Hook-export setup errors retain their actual operation, failing path and errno;
only the invocation-owned temporary root is normalized to `{ROOT}`.

Unix controller cleanup reaps an exited leader before signaling its remaining
process group. A Darwin permission error is retried after reaping; only a missing
group counts as finished cleanup. An inaccessible live group still fails.
Comparison artifacts retain every mismatch as well as the first ten summaries.

Windows crontab process execution is **not accepted** until the candidate's native
contracts pass. Paired Go/Rust process probes use real PE executables, batch
scripts, and PE files with batch extensions. They retain raw argv, binary stdin,
actual errors and typed exit codes for both read and write operations. Equal
command output cannot conceal changed argv or stdin. Windows also does not
execute generated Unix shell hooks. Unix hook tests do not certify shells that
report a skip.

Windows crontab-sync system synchronization and uninstall are also **not
accepted** until their new APIs and native tests pass on both Windows hosts.
Portable previews do not certify installed system crontabs. Runner's existing
Unix tests do not certify Windows behavior; only the additional native execution,
cancellation, descendant leases and fresh corpus results can provide that
evidence. The identity artifact records these limits explicitly.

Only fixture executables are on the subprocess search path. Bootstrap registration
targets a compiled fake `dotfiles` executable that records argv in a disposable
directory. No installed override is activated, no real crontab is installed, and
no release or tag is created. System-temp fixtures clean themselves up. Build
scratch uses unique children of `.tmp/`; build-only temp overrides do not leak
into tests. Windows retains the runner's provisioned `TEMP` and `TMP` so native
APIs still have a writable temporary directory. Subprocess deadlines terminate
Unix process groups or Windows process trees while their leaders are running;
fixture-specific harnesses own their child lifecycle. GitHub's job timeout bounds
the entire run.

## Dispatch after integration

The parent owns publication, integration and CI execution. First integrate the
workflow, controller, transport and all native examples into the repository; GitHub requires
the dispatchable workflow to exist on the default branch. Then dispatch the
integrated branch explicitly:

```sh
gh workflow run rust-migration.yml --repo alexgorbatchev/cron-person-cli --ref main
gh run list --repo alexgorbatchev/cron-person-cli --workflow rust-migration.yml --limit 5
gh run view RUN_ID --repo alexgorbatchev/cron-person-cli --json headSha,status,conclusion,jobs,url
```

Substitute the integrated branch for `main` when appropriate. Do not dispatch a
revision missing the examples, fixture transport or controller. All six matrix
jobs must execute on the same integrated revision; retain their run URL and
conclusions before recording native acceptance. A compile-only result, skipped
platform or successful local Linux run does not establish six-platform parity.

Allow approximately 8–20 minutes elapsed with six parallel jobs and warm caches,
or 15–30 minutes cold, excluding runner queues. These are planning estimates,
not hosted measurements. Each job has a 35-minute timeout; six jobs can consume
up to 210 runner-minutes. Per-command timeouts are normally three minutes.

The artifact `native-foundations-TARGET-ATTEMPT` retains revision/host identity,
coverage limits, case counts, mismatches, phase outcomes and command timings for
seven days. Raw probe logs and compiled binaries are not uploaded. Normal Go
tests still run in their original CI; this migration workflow is not a replacement
for its coverage, race, vulnerability or release gates.

## Local reproduction

Use an already provisioned native Go toolchain selected by `go.mod`, Rust 1.100.0
and uv. Fetch dependencies explicitly before running offline phases:

```sh
go mod download
cargo fetch --locked --manifest-path rust/display-rs/Cargo.toml
cargo fetch --locked --manifest-path rust/filelock-rs/Cargo.toml
cargo fetch --locked --manifest-path rust/hook-rs/Cargo.toml
cargo fetch --locked --manifest-path rust/crontab-rs/Cargo.toml
cargo fetch --locked --manifest-path rust/bootstrap-rs/Cargo.toml
uv run --no-project python -W error::ResourceWarning rust/reference/test_native_ci.py
uv run --no-project python rust/reference/native-ci.py --phase prepare --target x86_64-unknown-linux-gnu --goos linux --goarch amd64 --runner-arch X64 --evidence .state/native-ci-local-UNIQUE
uv run --no-project python rust/reference/native-ci.py --phase contracts --target x86_64-unknown-linux-gnu --goos linux --goarch amd64 --runner-arch X64 --evidence .state/native-ci-local-UNIQUE
```

Replace the host tuple and use an invocation-unique evidence directory. Run
`test`, `lint` and `compile` through the same flags. `--unit` and `--feature` can
limit a local check; hosted acceptance runs every selected unit and both feature
modes. Tests use `GOTOOLCHAIN=local`, `GOPROXY=off` and Cargo offline mode, so put
the actual selected Go compiler on `PATH` rather than relying on a launcher to
download it during a fixture. Reuse the normal Cargo target through
`CARGO_TARGET_DIR` and measure attributable growth against the task's storage cap.

The controller does not modify recordings, fingerprints, source accounting or
gate configuration. The migration owner separately runs the activated
`rust-anything` executable from `.state/rust-active-migration-tool.json`, preserving
original corpus bytes and the existing size limit of three times the original
source lines plus 50 lines. The explicit workflow/controller lists now include
twelve libraries. The seven additions require publication and a new complete
six-host run before native acceptance. The application candidate remains outside
this library workflow.

## Assembled application qualification

Set `application_qualification_only=true` on the registered migration workflow
to run the separate Linux x64 application job. It builds the Go reference from
the checked-out source, retains its source hashes, binary hash and build metadata,
and runs application formatting, a candidate binary build, strict Clippy, the
complete test suite and the opt-in help, operational argument and completion
matrices against that executable. Commands run offline after
dependency setup. Each result and diagnostic is retained, including failed
regressions; a failed check fails qualification.

The job also builds an optimized Go reference with the same compiled version as
the stripped Rust candidate. It measures five paired process invocations after
one warmup for each original capacity workload: status, task listing, crontab
preview, the silent authorized prompt hook and approval, at 10, 100 and 1000
directories with ten tasks each. Both implementations receive the same files
and restored authorization snapshot. Fixture preparation is outside the timing;
process startup, output capture and store I/O are included. Exit status and all
output must agree before accepting timings; only the actual executable path in
crontab preview is normalized. Native execution requires an empty fallback log
and an unavailable Go fallback executable. Missing workloads, incomplete pairs
and mismatches fail qualification and retain their actual evidence.

The evidence artifact retains every check result and reference provenance. A
separate seven-day comparison artifact retains the candidate binary, current Go
reference and source notices for terminal captures. Its existence does not imply
that tests passed or that the candidate is accepted.

For local reproduction on provisioned native Linux x64, fetch the locked app
dependencies and run `just rust-app-qualification .state/application-UNIQUE`.
This builds both implementations and requires sufficient allocated disk space.
The application job does not establish six-host, HTTP dashboard, standalone
binary or release acceptance. Library qualification remains independent.

## Real Debian cron qualification

Set `daemon_qualification_only=true` on the registered migration workflow to
invoke the separate Linux x64 real-cron job. This input takes precedence over
the other qualification selections. The job builds actual initial and upgraded
Go and Rust versions and executes each implementation in its own disposable
Debian cron container. It requires actual minute fires, approval-change and
revocation refusals, successful in-place and moved-executable upgrades, exact
preservation of the personal crontab entry after uninstall, and zero native Go
fallbacks. It never installs a host crontab.

The job uses Ubuntu 22.04 so its GNU binary can start in the unchanged Debian
Bookworm fixture; actual container startup remains mandatory. The Docker image
cache is attributed to the current fixture source. All command timings, binary
versions and hashes, ordered assertion receipts and owned-container cleanup
results are retained. A final cancellation step removes only containers bearing
the persisted invocation identity. The explicit ignored Cargo tests require
Docker and the four genuinely versioned input binaries; ordinary Cargo tests
remain offline and hermetic. Run the complete provisioned controller with:

```sh
uv run --no-project python -B -W error::ResourceWarning rust/reference/daemon-qualification.py --evidence .state/daemon-UNIQUE
```

The evidence path must not already exist. This is independent of application,
library and release qualification; source preparation or controller unit tests
do not establish that any scheduled task actually fired.

## Native acceptance

The [six-host run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46175452878)
passes on the integrated repair `c3b1ee8fde67740a0f3fb85628aaadbccbc7bed1`.
All host identity, formatting, strict Clippy, default/plain tests, fresh Go/Rust
contracts and compilation phases pass. Retained host summaries contain 69,634
comparisons with zero mismatches across 1,870 contract-controller commands.
Repeated feature-mode and host comparisons are included in that total.

| Native host | Compared observations | Rust setup | Dependency fetch | Clippy | Tests | Compile |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Linux x64 | 11,697 | 12 s | 4 s | 10 s | 24 s | 10 s |
| Linux ARM64 | 11,697 | 6 s | 4 s | 13 s | 33 s | 6 s |
| macOS x64 | 11,697 | 13 s | 11 s | 40 s | 79 s | 11 s |
| macOS ARM64 | 11,697 | 10 s | 13 s | 24 s | 48 s | 9 s |
| Windows x64 | 11,423 | 11 s | 17 s | 20 s | 39 s | 11 s |
| Windows ARM64 | 11,423 | 12 s | 24 s | 27 s | 50 s | 10 s |

Times come from the actual workflow step timestamps. Setup and dependency fetch
do not dominate the jobs; the workflow retains its native download/build caches.
Windows bootstrap executes 18 process cases per feature mode; Unix executes 11.
Windows crontab remains text-only because its published process API is Unix-only.
This evidence accepts the documented five-library foundation scope, including
the actual repaired Windows and Darwin branches. It does not accept application
commands, the HTTP dashboard, unlisted libraries or a standalone Rust release.

## Historical failure and repair

The [first hosted run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46164789831)
at `9edd8d76ff4e4948b2bcd4e0df5f1c1fcc9cddd1` fails on all six
hosts. The unit ledgers for [bootstrap](../units/bootstrap.md),
[crontab](../units/crontab.md) and [filelock](../units/filelock.md) record the
actual failures and source-backed corrections. Local Linux
fresh comparisons match 169 bootstrap, 1,793 crontab and 62 filelock cases;
default/plain tests and strict Clippy pass. The expanded bootstrap process
contracts match 11 cases per mode on Linux and define 18 per mode on Windows.
Windows GNU and Darwin ARM strict cross-Clippy pass but do not establish native
acceptance. Parent qualification completes all 36 unchanged migration checks:
169/169 bootstrap, 1,793/1,793 crontab and 62/62 filelock observations. Final
Linux default/plain tests and fresh contracts pass. Bounded coverage includes
every compiled first-party implementation/adapter file and excludes generated
FFI/wire, tests, warm dependencies and uncompiled platform modules. Line/function
percentages are 93.47/90.48 for bootstrap, 94.95/93.88 for crontab and
96.21/95.35 for filelock. Owned instrumentation is removed after export; normal
incrementals remain. The successful native run above uses unchanged corpus
bytes, source accounting and gates.

## Controller files

The controller source consists of these files. Unit repairs also affect the
published foundational libraries and their reference tests; the recordings,
normal Go workflows and shared migration accounting remain unchanged.

- `.github/workflows/rust-migration.yml`
- `rust/reference/native-ci.py`
- `rust/reference/test_native_ci.py`
- `rust/reference/native-ci/main.go.txt`
- `rust/reference/native-ci/transport.rs`
- `rust/display-rs/examples/native_ci.rs`
- `rust/hook-rs/examples/native_ci.rs`
- `rust/crontab-rs/examples/native_ci.rs`
- `rust/bootstrap-rs/examples/native_ci.rs`
- `rust/cronrc-rs/examples/native_ci.rs`
- `rust/config-rs/examples/native_ci.rs`
- `rust/history-rs/examples/native_ci.rs`
- `rust/store-rs/examples/native_ci.rs`
- `rust/runner-rs/examples/native_ci.rs`
- `rust/hook-export-rs/examples/native_ci.rs`
- `rust/crontab-sync-rs/examples/native_ci.rs`
- `rust/research/native-ci.md`

## Source preparation and pending native acceptance

The seven-library extension has local source/controller and partial Rust evidence. All
6,490 inputs produced complete replies from the newly compiled native Go
transport. The controller suite runs 26 hermetic checks on Linux after fixture preparation,
including real Go locks/follow/retention and process cancellation on both
self-check endpoints. Its Python executable shim self-check is Unix-only;
the actual native runner contracts remain enabled on Windows. These self-checks validate controller orchestration;
they provide no Rust parity evidence. Formatting checks cover all twelve crate
manifests. Local Linux fresh Go/Rust contracts pass for cronrc, config, history
and store with both default and plain features. Store's default route includes
the actual shared-library bridge. The runner default build was interrupted by
the local artifact budget before producing a contract result; runner, hook-export
and crontab-sync still require integrated execution. The six-host workflow must
run on the published source revision before native acceptance. The five-library
hosted results above accept only their original scope.

Source attribution: new cronrc/config examples call their published adapters;
store includes the genuine `tests/support/fixture.rs`; history includes its
genuine `tests/support/probe.rs`. Runner calls `Runner::exec` with native
`Context`, `ExecOptions`, `Store` and `Log`. Hook export calls
`handle_hook_export`; crontab sync calls `preview` and `Store::allow`. The Go
transport calls the original reference packages and production directory APIs;
the lifecycle probes are the existing `history-native` and `runner-native`
consumers. These are fixture transports, without copied runtime decisions.

## Action references

The workflow follows the repository's stable-major action convention for
[checkout](https://github.com/actions/checkout),
[Go setup](https://github.com/actions/setup-go),
[cache](https://github.com/actions/cache) and
[artifact upload](https://github.com/actions/upload-artifact).
[uv setup](https://github.com/astral-sh/setup-uv) selects a native Python 3.14
interpreter without creating or changing the shared `.venv`. Only selected Cargo
registry/git, native target, toolchain and uv/Go cache paths are cached; Cargo and
Rustup home roots are not cached wholesale.
