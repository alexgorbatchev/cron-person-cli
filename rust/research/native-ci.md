---
created_on: 2026-11-28 08:02
last_modified: 2026-11-28 08:10
status: current
---

# Native migration verification

This runbook is for reviewers and the migration owner running the published Rust
foundations against the real Go implementation. The manual
[`rust-migration.yml`](../../.github/workflows/rust-migration.yml) workflow covers
display, filelock, hook, crontab and development bootstrap. The normal Go CI and
release workflows retain their existing triggers and checks.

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

Rust 1.100.0 matches the five crate manifests. The Intel macOS target is currently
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
default features and `--no-default-features`. The native Go CLI and five Rust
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

| Unit | Executed behavior |
| --- | --- |
| Display | Byte-preserving path/error formatting, native home environment handling, Windows drive, slash, UNC and extended path inputs. Both bridge and direct native API are compared. |
| Filelock | Fresh scenario errors plus real Go/Rust holder/waiter interoperability in all four language pairings. Blocking, contention, unlock, close, exit, kill, inheritance, retained files and Windows byte-range/share behavior run through the existing native harness under both feature modes. |
| Hook | String and byte generation compared to Go under both features. Existing shell execution tests run on Unix and explicitly skip shells absent from the image. |
| Crontab | Text transformation bytes under both features. On Unix, fresh Go/Rust process corpus comparisons cover fake crontab argv, installed bytes, lookup, failures, diagnostics and signals; direct native tests exercise pipe pressure and process behavior with both features. |
| Bootstrap | Native compiled fake executables replace shell scripts for cross-platform lookup, argv/Unicode, cwd, missing executables, empty commands, failing status, bounded stderr and registration effects under both features. On Unix, the default-feature corpus is also replayed against fresh Go and Rust executables, including the actual main. Existing native Unix tests cover signals, broken pipes and non-UTF-8 paths. |

Windows crontab process execution is **not accepted**: the published native API
and its process fixtures are Unix-only. Its Windows job verifies the text API;
bootstrap supplies actual native Windows process contracts. The identity artifact
records this boundary. Windows also does not execute generated Unix shell hooks.
Unix hook tests do not certify shells that report a skip.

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
workflow and all ten implementation files into the repository; GitHub requires
the dispatchable workflow to exist on the default branch. Then dispatch the
integrated branch explicitly:

```sh
gh workflow run rust-migration.yml --repo alexgorbatchev/cron-person-cli --ref main
gh run list --repo alexgorbatchev/cron-person-cli --workflow rust-migration.yml --limit 5
gh run watch RUN_ID --repo alexgorbatchev/cron-person-cli --exit-status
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
source lines plus 50 lines. Add new units
to the explicit workflow/controller lists only after the parent accepts and
publishes their source. Configuration, cronrc, history, store and application
candidates remain outside this workflow.

## Implementation files

The implementation adds these ten files. Existing published library sources,
recordings, normal Go workflows and shared migration accounting are unchanged.

- `.github/workflows/rust-migration.yml`
- `rust/reference/native-ci.py`
- `rust/reference/test_native_ci.py`
- `rust/reference/native-ci/main.go.txt`
- `rust/reference/native-ci/transport.rs`
- `rust/display-rs/examples/native_ci.rs`
- `rust/hook-rs/examples/native_ci.rs`
- `rust/crontab-rs/examples/native_ci.rs`
- `rust/bootstrap-rs/examples/native_ci.rs`
- `rust/research/native-ci.md`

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
