---
created_on: 2026-11-29 13:36
last_modified: 2026-12-01 04:50
status: current
---

# Native release candidate verification

This reference is for maintainers qualifying native build artifacts. Development
commands and the release workflow build the standalone Rust application with its
embedded dashboard. The published-release verifier accepts Go and strictly
identified native binaries. The candidate helper does not create tags, publish
releases or download assets; the release workflow publishes qualified archives
for an existing release tag.

## Version and binary identity

The Rust application keeps the original unversioned output, `0.0.1`. Cargo's
package version remains independent. Its automatically discovered build script
accepts one explicit build-time override, `CRON_PERSON_BUILD_VERSION`, validates
an ASCII semantic version of at most 128 bytes, and obtains the compilation
target from Cargo's `TARGET`. No runtime environment lookup changes the version.
Both `--version` and status use the same compiled value. The build script reads
no other user-owned environment variable and invalid version inputs fail before
Cargo receives generated compiler directives.

[`scripts/rust_release.py`](../../scripts/rust_release.py) selects:

- No version option: `0.0.1`.
- `--tag vX.Y.Z`: `X.Y.Z`, including valid prerelease/build identifiers.
- `--version VERSION`: the explicit validated value.
- `--development`: `999.0.0-dev--<release>+<revision>`, using the nearest reachable
  `v[0-9]*` tag without `v`, or `0.0.0` when none exists, and
  `git rev-parse --short HEAD`. This matches the existing development recipe for
  its documented release tags. A generated value that is not a semantic version
  fails instead of entering the binary.

The final executable carries a private NUL-delimited record:

```text
\0cron-person-native-build-v1\0<VERSION>\0<TARGET>\0end-cron-person-native-build\0
```

This is offline build identification, not authentication or a new CLI output
format. Trusted release provenance and checksums remain necessary. The verifier
requires exactly one record, the expected version and Rust target, and a matching
ELF, Mach-O or PE machine/platform. It does not trust the archive or binary name.
Malformed/unsupported headers, duplicate records and absent/truncated records fail.
Inspection is limited to the six supported 64-bit executable formats and a
256 MiB binary; it is not a general object-file validator.

The startup reference uses `black_box` alongside `#[used]`. Rust documents that
[`#[used]` alone does not retain final linked data](https://doc.rust-lang.org/reference/abi.html#the-used-attribute)
and [`black_box` is a best-effort optimization barrier](https://doc.rust-lang.org/std/hint/fn.black_box.html).
Final stripped/LTO binaries must therefore pass the byte inspection and real
startup checks. Source inspection does not establish retention.

The format readers follow the [PE specification](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format),
[ELF definitions](https://go.dev/src/debug/elf/elf.go) and
[Mach-O load-command definitions](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h).
The build-time environment wiring follows [Cargo's build-script interface](https://doc.rust-lang.org/cargo/reference/build-scripts.html).

## Targets and Linux linkage

| Archive target | Rust release target | Additional verification |
| --- | --- | --- |
| `linux/amd64` | `x86_64-unknown-linux-gnu` | ELF machine 62; no claimed glibc-version floor |
| `linux/arm64` | `aarch64-unknown-linux-musl` | ELF machine 183; neither `PT_INTERP` nor `PT_DYNAMIC` allowed |
| `darwin/amd64` | `x86_64-apple-darwin` | Executable Mach-O, macOS load-command platform |
| `darwin/arm64` | `aarch64-apple-darwin` | Executable Mach-O, macOS load-command platform |
| `windows/amd64` | `x86_64-pc-windows-msvc` | Executable PE32+, AMD64 machine |
| `windows/arm64` | `aarch64-pc-windows-msvc` | Executable PE32+, ARM64 machine |

The Linux split follows the actual published
[`v1.0.0` assets](https://github.com/alexgorbatchev/cron-person-cli/releases/tag/v1.0.0),
inspected without execution:

| Archive | SHA-256 | Observed ELF linkage |
| --- | --- | --- |
| `cron-person_1.0.0_linux_amd64.tar.gz` | `d00595acfe36f181293b5938996c300e80031a087cc6d095b0f3e1acd14c22ee` | Both `PT_INTERP` and `PT_DYNAMIC` |
| `cron-person_1.0.0_linux_arm64.tar.gz` | `9e33ea43342535e68dbacc389d6b5bfd838181c1b3c9b467cac94733082dc254` | Neither segment |

The retained parent receipt records binary hashes, sizes and segment types. The
GoReleaser configuration has no `CGO_ENABLED` override; its absence cannot prove
static linkage because [the Go builder inherits its environment](https://goreleaser.com/customization/builds/builders/go/).
The existing library/application qualification workflow's GNU ARM64 target does
not establish release equivalence. Release qualification must separately provide
the ARM64 musl standard library and linker, build the linked binary, inspect its
program headers and execute it on native Linux ARM64. No local target install or
linker provision is required locally. The hosted controller uses the pinned
Rust distribution's bundled `rust-lld` and ARM64 musl self-contained objects,
records their hashes and scopes linker flags to that target. It preserves the
ARM64 Cortex-A53 linker mitigation. Minimum glibc/macOS/Windows
runtime and native SDK compatibility remain separate qualification requirements.

## Hosted binary proof

The opt-in [six-host workflow](../../.github/workflows/rust-release-qualification.yml)
runs through the existing migration dispatcher's `release_qualification_only=true`
input. It restores pinned toolchains and dependencies, requires native host
identity, builds stripped/thin-LTO candidates, executes each on its own host,
checks linked-release regressions and packages both aliases. Its aggregate
requires all six proofs from identical source bytes, twelve archives and
`checksums.txt`. The Python inspector, existing Go release verifier and standalone
Rust verifier must pass. The Go test serves the actual thirteen assets over one
loopback HTTP fixture and invokes both production verifiers with the same
configuration, version and URLs. Rust must return the complete successful Go
output exactly. A missing Rust artifact fails after the independent Go control.
Failures remain visible independently; no tag or release is published.

The aggregate builds the Rust verifier offline with the locked dependencies and
an explicit native target. It checks Python and runner architecture, pinned Rust
compiler identity, the actual compiler path and hash, Cargo artifact attribution,
and the executable's object target before execution. Pinned Go source/timezone
identity is captured before that build. The verifier's hash is checked again
after archive acceptance; foreign archive executables are inspected only.

The aggregate owns the complete Go-test process group, including the Rust probe
and native version children. Its cleanup runs on success, failure and catchable
cancellation. Request bytes are retained before probe startup; stdout and stderr
stream directly to owned evidence files. Cancellation records an incomplete
result with its signal, and report upload remains enabled when reports exist.
These transport checks supplement the verifier SDK parity, coverage and native
platform gates; they do not replace them.

Run from the repository root on each of the six native hosts, using the existing
pinned toolchain, restored dependency caches and invocation-owned output paths.
`CARGO_TARGET_DIR` must name the host controller's existing target root. The
release target/linker and locked dependencies must already be provisioned; the
helper uses `--locked --offline` and does not install dependencies. The helper
sets stripping, thin LTO and one codegen unit only for its build subprocess.

The following POSIX example qualifies Linux amd64. Adapt environment assignment
syntax on Windows, use the table's native target, and use `.exe` in its output
path. Passing a foreign target to `verify-binary --run` fails.

```sh
uv run --no-project python -B -W error::ResourceWarning -m unittest discover -s scripts -p test_rust_release.py -v
cargo test --manifest-path rust/app/Cargo.toml --locked --offline --test build_metadata

uv run --no-project python -B scripts/rust_release.py plan --tag v1.2.3
uv run --no-project python -B scripts/rust_release.py build \
  --target linux/amd64 --tag v1.2.3 \
  --target-dir "$CARGO_TARGET_DIR" --output "$RUNNER_TEMP/native-release/cron-person"
uv run --no-project python -B scripts/rust_release.py verify-binary \
  --target linux/amd64 --version 1.2.3 \
  --binary "$RUNNER_TEMP/native-release/cron-person" --run

CRON_PERSON_REQUIRE_LINKED_RELEASE=1 \
CRON_PERSON_RUST_RELEASE_BINARY="$RUNNER_TEMP/native-release/cron-person" \
CRON_PERSON_RUST_RELEASE_VERSION=1.2.3 \
CRON_PERSON_RUST_RELEASE_TARGET=linux/amd64 \
uv run --no-project python -B -W error::ResourceWarning -m unittest discover \
  -s scripts -p test_rust_release.py -k LinkedReleaseProof -v
```

The first Python command exercises nonrunnable object-format fixtures, real Git
version selection, actual archive/checksum I/O and Linux SIGTERM cleanup. Its
linked-release case explicitly skips without all artifact inputs. The last
command requires them and fails if absent; it verifies the actual final binary,
runs `--version` with a missing Go reference and an empty fallback receipt,
rejects wrong expected architecture/version and an appended duplicate marker,
and checks both packaged aliases preserve the binary hash. It supplements the
Rust integration test's real version/status consistency; it does not replace
application, HTTP, CLI, coverage or platform acceptance.

The helper catches SIGTERM/SIGINT during an owned command, restores prior handlers
and stops its Unix process group on exceptional exit. Escalation still completes
when the leader exits before a redirected TERM-ignoring descendant. The Linux
regression uses a real subprocess tree, socket readiness and a temporary subreaper
to prove death/reaping without leaving fixtures. Windows cleanup uses `taskkill`
with tree termination and direct-child reaping. Windows forced termination that
bypasses Python's signal handling requires the hosting runner's process cleanup;
the Linux regression does not establish Windows cancellation acceptance.

After every target passes, rerun version selection/build with `--development`
on a native host and verify the resulting version identically. Keep development
and release binaries in separate output paths. Record elapsed commands, toolchain,
host architecture, source revision, final binary hash, external runtime libraries
and the complete test results before accepting the candidate.

## Archive verification and future integration

For each target, `package` emits the existing versioned and unversioned archive
names, uses ZIP for Windows and tar.gz for Unix, and includes the binary at the
archive root. It retains the repository license/readme, existing Rust source-port
notices under their established names, and the embedded frontend's notices.
These notices do not replace a complete dependency-license collection; that
collection must be qualified before publication. Existing archives are preserved;
partial archives created by a failing invocation are removed.

With binaries outside an otherwise empty asset directory:

```sh
uv run --no-project python -B scripts/rust_release.py package \
  --target linux/amd64 --version 1.2.3 \
  --binary "$RUNNER_TEMP/native-release/cron-person" --directory "$RUNNER_TEMP/native-assets"
```

Repeat for all six qualified binaries into that directory, then:

```sh
uv run --no-project python -B scripts/rust_release.py checksums \
  --version 1.2.3 --directory "$RUNNER_TEMP/native-assets"
uv run --no-project python -B scripts/rust_release.py verify-assets \
  --version 1.2.3 --directory "$RUNNER_TEMP/native-assets"
```

Verification requires exactly twelve archives plus `checksums.txt`, checks every
archive's actual executable identity/target, rejects duplicate or linked binary
members, and validates all archive hashes. Independent archive failures are
reported together. It does not verify the GitHub workflow run or release API.

The existing [`scripts/verify-release`](../../scripts/verify-release/main.go)
continues accepting Go releases through Go build information, preserving their
target/version errors. Only Go's narrow absent-build-info error permits native
inspection; remaining Go headers, sections or runtime framing reject that
fallback, including malformed Go binaries with an appended native record.
Native inspection uses Go's `debug/elf`, `debug/macho` and `debug/pe` packages,
so ordinary `just verify-release` requires no Python. Workflow success, inventory,
checksums and startup on the verifier's own host remain mandatory.

The aggregate runs the real verifier against all downloaded assets through
loopback HTTP, using the actual GoReleaser target inventory. Reproduce that
required proof with all thirteen actual asset files present:

```sh
CRON_PERSON_REQUIRE_NATIVE_RELEASE_ASSETS=1 \
CRON_PERSON_NATIVE_RELEASE_ASSETS="$RUNNER_TEMP/native-assets" \
CRON_PERSON_NATIVE_RELEASE_VERSION=1.2.3 \
go test -v -count=1 -timeout=180s -run '^TestNativeReleaseAssets$' ./scripts/verify-release
```

The test fails on missing inputs when required, verifies downloads/checksums,
inspects every binary, executes only same-host binaries with Go fallback disabled,
and records owned scratch/process cleanup. Ordinary package tests explicitly
skip this actual-assets proof without supplied artifacts; parser fixtures alone
do not establish native release acceptance.

## Current evidence boundary

Source formatting and Python AST parsing pass. All 15 nonlinked Python tests
pass; the remaining linked-release proof explicitly skips without a candidate.
The genuine Linux SIGTERM subprocess regression includes descendant cleanup.
Ten offline notice-inventory tests pass. The actual deterministic inventory
covers 118 third-party packages and 333 normal/build target edges, retaining 85
unique exact source texts; all 13 local resolved feature sets are empty. Its
freshness check passes. This inventories source notices and does not assert
per-target linkage or legal compliance. Source-port/frontend notices remain
packaged separately.

The assembled hosted application run at `0034e2c` builds and executes a stripped,
thin-LTO Linux amd64 candidate, version `1.2.3-qualification.1+0034e2c`, with all
16 helper tests passing. Its 4,798,256-byte binary has SHA-256
`924c8ebc2a42fab52d789dca0b4cbbab58ceacf7ba6d25ffad3dee0774bd5769`.
The existing Go verifier also accepts that actual binary and both packaged
aliases and rejects wrong expected versions/targets. This Linux evidence does
not establish the other five release targets. All six native release builds and
the aggregate twelve-archive proof remain pending. Full application acceptance
also remains blocked by preserved timezone and recording regressions. No local
Rust compilation, release publication or pipeline cutover is claimed.
