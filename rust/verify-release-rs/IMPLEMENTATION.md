---
created_on: 2026-11-29 15:31
last_modified: 2026-11-29 16:11
status: current
---

# Native published-release verifier candidate

This is an isolated source candidate for replacing the developer release
verifier's Go dependency. Reviewers and qualification owners should use this
inventory to distinguish implemented source from execution evidence. The default
recipes and production Go verifier remain unchanged. No native verifier binary
has been compiled or run, and this unit has no behavioral acceptance claim.

## Original surfaces and implementation

| Original surface | Native implementation | Effects and preserved sequencing |
| --- | --- | --- |
| `main`, `run` | `lib::run`, `main.rs` | Exactly one literal tag, including `--`, empty and raw Unix bytes; usage/status 2 otherwise; `FAIL:`/status 1 on verification failure |
| `loadConfig` | `verifier::load_config` | Reads `.goreleaser.yml`, first YAML document, requires project name and exactly one build |
| `verify`, `report` | `Verifier::verify`, `report` | Workflow failure does not suppress release lookup; phase successes print immediately; joined errors retain phase order; scratch is dropped on all returns |
| `checkWorkflow` | `Verifier::check_workflow` | Encoded tag query, first matching push run, required verify/release jobs, successful conclusions and release-after-verification ordering |
| `checkAssets` | `Verifier::check_assets` | Both archive aliases per target, extra/missing inventory, downloads in supplied order, checksum then extraction/identity checks, same-host-only `--version` execution |
| `get`, `getJSON`, `download` | `Verifier` methods | Five-minute total GET timeout including redirects, ten-request limit, Go original-host/subdomain authorization trust and sticky stripping, token initially only on API requests, status 200 required, first JSON value, streamed download and joined copy/close failures |
| `readChecksums`, `fileSHA256` | `archive::checksums`, `sha256` | Scanner line limit, CRLF handling, first double-space separator, last duplicate wins, raw byte keys/values, streamed hash |
| `extract`, `writeExecutable` | `archive::extract`, `write_executable` | First exact member; ZIP central order/duplicates and gzip multistream; selected bytes only; Unix creation mode 0700; copy error precedes checked close error |
| `checkBinary`, `injectedVersion` | `native::check_binary`, `buildinfo`, `compat` | Legacy Go metadata first, last build setting and linker assignment, raw setting bytes, no successful-Go downgrade; native fallback only after true absence |
| `checkRunningVersion` | `verifier::check_running_version` | Captures stdout, ignores successful stderr, Go whitespace/quoting, preserves child failure status; foreign target binaries are never executed |
| Native marker/format helpers | `native` | Unique bounded NUL identity, semantic version/target, real object architecture and executable/platform constraints; Linux ARM64 rejects dynamic segments |

Legacy metadata covers inline and pointer forms, both pointer sizes and byte
orders; ELF, PE, Mach-O, Plan 9 and XCOFF source paths are present. XCOFF and several
less common table combinations lack characterization fixtures. Object validation
is delegated to `object`; it does not establish complete Go parser equivalence.
Raw Unix paths/argv/build strings and diagnostic nesting use byte-valued types.
Windows `OsString` conversion preserves isolated UTF-16 surrogates through WTF-8,
matching the pinned Go boundary; malformed non-WTF-8 bytes decode one replacement
per byte. Windows filesystem diagnostics use the original English-first system
formatter and preserve its capitalization/CRLF trimming. Native-host
qualification remains required.

The six native mappings are Linux amd64 GNU, Linux arm64 musl, Darwin amd64/arm64,
and Windows amd64/arm64 MSVC. Native reads are bounded to 256 MiB. Legacy Go reads
retain lazy `ReaderAt` behavior and are not subject to that native-only limit.

## Genuine original characterization

`reference/adapter.go.txt` is a data-only transport around the unchanged Go
methods. `reference/qualify.py` copies only the production verifier files into an
invocation-owned directory, renames the unique original `main` entry point,
builds the adapter with the repository Go toolchain, and records actual replies
twice. Every reply includes complete error/output values and loopback HTTP
requests/authentication. Only owned scratch paths and loopback addresses are
normalized. Raw-byte observations include base64 fields. This adapter is not
shipped in the native binary.

The latest two Linux amd64 Go recordings contain 235 cases. They retain exact
production-source, adapter, Go toolchain, binary and input fingerprints. 234
replies are stable. The one multiple-missing-assets case produces differing
complete nine-line error orders because the original iterates a Go map. No case
or error is dropped, sorted, waived or treated as an accepted difference.

The current prepared corpus has 256 inputs: those exact 235 inputs followed by
four OS-error cases and seventeen redirect cases. The added data-only fixtures
route named `.verifier.test` hosts to the owned loopback listener; original Go
`http.Client` still makes every redirect/header decision. They cover the five
followed status codes, relative/escaped-dot/space/backslash paths, subdomains,
unrelated hosts, sticky stripping after returning to a trusted host, the request
limit, missing Location, and token isolation for release downloads. Extended
observations retain Host and Referer as well as Authorization. Those 21 cases
have not been recorded or replayed against either implementation yet.

The generated `tests/fixtures.json` contains 37 input fixtures, not stored output
implementation. Native tests cover six object formats/identities, legacy fallback
refusal, large lazy Go reads and bounded native reads, ZIP/TAR first member and
duplicates, concatenated gzip, partial-reader errors, scanner behavior, YAML
document selection, Unicode quoting, raw paths/settings/argv, API header bytes
and real child stdout/status handling. These tests are prepared and unexecuted.

The reference controller has thirteen executed hermetic checks, including
redirect fixture headers, dynamic named-host routing fields, stable address
normalization, HTTP fixture shutdown, transport timeout/reaping, unexpected
output failure, byte-preserving fixtures and complete multi-error retention.
The hosted qualification controller has thirteen further hermetic checks for
lockfile/artifact attribution, strict full replies/provenance, crash/timeout/
cancellation evidence and nested process cleanup. Formatting and prior offline
no-dependency manifest inspection pass. No local Rust build, test, coverage,
Clippy, cache copy or dependency resolution has run.

## Hosted qualification entry points

Run from the repository root in an allocated hosted environment:

```sh
cargo generate-lockfile --manifest-path rust/verify-release-rs/Cargo.toml
cargo test --manifest-path rust/verify-release-rs/Cargo.toml --all-features
cargo clippy --manifest-path rust/verify-release-rs/Cargo.toml --all-targets --all-features -- -D warnings
cargo build --manifest-path rust/verify-release-rs/Cargo.toml --features characterization --bins
```

The replay command takes the actual built probe path, including `.exe` on Windows
or an explicit shared target directory:

```sh
python -B rust/verify-release-rs/reference/qualify.py --output .state/verifier-hosted-fresh --candidate /absolute/path/to/verify-release-probe
```

That command builds fresh Go reference source, records it twice, executes the
candidate and fails on any unequal reply or unstable original. It is a strict
paired process controller, not an executed rust-anything SDK bridge/gate. SDK
gate integration/attribution, shadow and benchmark evidence remain outstanding.
Any SDK wrapper must continue to call these real implementations and retain
omitted side effects explicitly; no adapter alone establishes full acceptance.

## Acceptance limits and next work

The decoder/schema/diagnostic policy and unstable missing-asset ordering require
the existing user decisions. This source candidate uses maintained decoders and
unsorted maps without granting either an exception. The current strict replay
cannot pass its unstable original case until the ordering policy is resolved.
Malformed YAML/object examples, JSON null-to-struct phase behavior and the full
repeated error orders are retained with the private handoff.

After those decisions, the owner must compile/resolve dependencies, inspect actual
Clippy/test failures, run native coverage with the unchanged threshold, qualify
all six hosts, compare actual twelve release archives and execute only matching
host binaries. Filesystem/errno text, partial I/O/close failures, network/TLS/
redirect failures, Go object edge layouts, timestamp/schema edge behavior and
Windows UTF-16/path semantics still require executable evidence. No performance
claim or native acceptance is inferred from original-only recordings.

Before default wiring, complete the genuine migration gate, full CLI/process
comparison, before/after terminal captures and independent rendered review.
Retain notices and collect dependency licenses from the resolved lockfile.
Default build/verify recipes, release workflows and the ordinary product command
catalog are intentionally outside this candidate's integration surface.
