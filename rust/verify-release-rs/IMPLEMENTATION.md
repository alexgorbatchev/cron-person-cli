---
created_on: 2026-11-29 15:31
last_modified: 2026-11-30 15:44
status: current
---

# Native published-release verifier candidate

This is an isolated source candidate for replacing the developer release
verifier's Go dependency. Reviewers and qualification owners should use this
inventory to distinguish implemented source from execution evidence. The default
recipes and production Go verifier remain unchanged. [Hosted Linux qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46530986585)
at `527c1d8` passes compilation, strict Clippy, 90 native tests and 580/580 paired
comparisons against two fresh stable Go recordings. The 324 additive observations
compare exactly; the original 256 retain one narrowly specified missing-assets
error-order comparator. This establishes the recorded Linux scope, not complete
decoder/network equivalence or six-platform acceptance. SDK gates, coverage,
shadow/benchmark and actual twelve-archive qualification remain open.

[Focused native qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46537751689)
at `46ae86c` passes formatting, strict Clippy, library and network contracts on
Linux, macOS and Windows, each x64 and ARM64. Complete paired replay on those
six hosts remains separate from these focused checks.

## Independent source coverage

The manual migration workflow's verifier `coverage` phase runs
`uv run --no-project python -B -W error::ResourceWarning rust/reference/verifier-coverage.py --evidence <new-directory>`
on native Linux x64 with the pinned compiler and matching LLVM tools. It reuses
the complete genuine verifier qualification controller, including two fresh Go
recordings and every strict input/provenance check. It also executes the shared
timezone crate's native tests. This controller is implemented; its measured
coverage result remains pending.

The denominator includes every verifier `src` file, including `main.rs`,
`lib.rs` and the real characterization `probe.rs`, plus every shared timezone
production source compiled on Linux. Only the two source-audited Windows-only
timezone modules and two complete YAML regression modules behind `cfg(test)`
are omitted; module-owner hashes pin those exclusions. Inline test definitions
are removed only after each raw LLVM mapping reconstructs exactly. Registry
dependencies and build scripts remain in the unfiltered compiler export but
cannot add coverage credit. Both packages independently require at least 90%
of production lines and functions. Shared timezone coverage cannot compensate
for uncovered verifier code, or conversely.

The controller retains Cargo's actual executable identities, every child raw
profile, the complete compressed LLVM export, per-file/function accounting,
source hashes and failed commands. A failed native suite or paired replay stays
failed even if coverage passes. This Linux metric does not replace six-host
behavior, genuine SDK gates, archive verification, shadowing or benchmarking.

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

The latest hosted Linux amd64 run records all 580 genuine inputs twice and
replays the actual attributed Rust probe. It reports no unexpected differences
or unstable originals. The original 256 include the demonstrated
multiple-missing-assets case whose complete nine-line error order can vary
because Go iterates a map; only that exact input permits complete error-byte
multiset comparison with multiplicity. The original 17 stable decoder failures
and raw 0xff Authorization regression are repaired and pass in the current run.

The corpus has 256 inputs: the earlier 235 inputs followed by
four OS-error cases and seventeen redirect cases. The added data-only fixtures
route named `.verifier.test` hosts to the owned loopback listener; original Go
`http.Client` still makes every redirect/header decision. They cover the five
followed status codes, relative/escaped-dot/space/backslash paths, subdomains,
unrelated hosts, sticky stripping after returning to a trusted host, the request
limit, missing Location, and token isolation for release downloads. Extended
observations retain Host and Referer as well as Authorization. Those 21 cases
were recorded and replayed in that hosted run. Original observations are retained
without sorting or rewriting.

The generated `tests/fixtures.json` contains 37 input fixtures, not stored output
implementation. Native tests cover six object formats/identities, legacy fallback
refusal, large lazy Go reads and bounded native reads, ZIP/TAR first member and
duplicates, concatenated gzip, partial-reader errors, scanner behavior, YAML
document selection, Unicode quoting, raw paths/settings/argv, API header bytes
and real child stdout/status handling. Additional tests retain the 17 actual
decoder replies verbatim and exercise raw Authorization together with escaped
dot/backslash paths, JSON null/case/duplicate fields, raw timestamp spelling,
and Go timestamp diagnostics/fallback forms. Byte-scanner tests cover malformed
UTF-8 inside/outside strings, surrogate replacement, exact syntax contexts,
first-value body-error precedence and the 10,000-level depth boundary. Wire tests
cover header whitespace and raw-byte preservation. All current native suites
pass on Linux: 35 library, one probe, three CLI, 15 general contracts, 20 gzip
contracts and 16 network contracts.

The reference and qualification controllers retain their original guard tests
and add separate-corpus input/provenance binding, complete ordered observations,
strict full-error comparison and actual short-body/raw-header fixture checks.
Selected Python controller guard and fixture tests have executed locally.
Permitted local validation is limited to bounded Python/source/data checks,
rustfmt and offline no-dependency metadata; none establishes Rust type, link or
runtime success.

## Source repair boundaries

JSON decoding uses an isolated Go-source-derived byte scanner because a UTF-8
JSON tokenizer cannot preserve Go's malformed-string acceptance or diagnostic
contexts. serde_json still decodes normalized string escapes. The scanner keeps
raw timestamp bytes, lexical numbers, repeated members and the first complete
JSON value. Schema projection keeps enclosing Go field/type context, null
semantics, repeated slice-element state and first saved type-error precedence.
Ignored deep subtrees, unvisited projection members/elements and incomplete scanner frames are released iteratively.

Proxy policy is separate from connection protocols. `proxy.rs` follows Go's
environment-variable priority, CGI-before-bypass check, canonical ports,
domain/IP/CIDR rules and byte-valued URL credentials. Tokio carries the small
Go-source-derived SOCKS5/5h handshake; Hyper supplies HTTP forward proxying and
CONNECT handshake/upgrade. Typed transport failures preserve their source
chains, distinguish header/body deadlines and retain stable truncated-body and
gzip diagnostics. Unmapped DNS/TLS/platform causes remain actual causes rather
than invented oracle strings. Authorization validates raw bytes before applying
Go's edge-whitespace serialization.

HTTP bodies and compressed archives share `gzip_diagnostic::GzipReader`.
flate2 performs byte reconstruction and checksum accumulation. A bounded
Go-source-derived sidecar validates gzip framing and DEFLATE read order to
produce Go's corruption offsets; decoder consumption totals do not substitute
for those offsets. Typed errors retain the real decoder or reader cause.
The output slice ends at the next miniz dictionary boundary to preserve every
byte produced before a failure, including calls starting at nonzero offsets.
The hosted controller verifies the pinned backend's actual unified features;
another backend cannot silently bypass the reviewed invariant. Twenty native
contracts, 38 strict paired gzip cases and one dictionary-boundary capture pass
in the recorded Linux run.

ELF identifier checks run before full-header reads, in Go class/data/version
order. Exposed enums use the closest lower named Go value. Timestamp parsing
follows Go's RFC3339/fallback diagnostic order before maintained calendar
arithmetic. Numeric offsets retain the unnamed numeric suffix or a matching
Unix Local-zone abbreviation from a maintained TZif reader.

YAML parsing uses libyaml events through the pinned maintained
`unsafe-libyaml-norway` crate. An isolated allocation-owning boundary copies
tags, scalar styles, anchor names and parser marks before deleting each event.
The arena retains alias identity, including cycles and reused anchor names.
Ordered projection checks duplicates in visited mappings before assigning
fields, applies first-wins merges and explicit-null precedence, and enforces
Go's alias limits. Scalar resolution follows yaml.v3, while byte-valued fields
retain arbitrary `!!binary` output. First-document parsing stops before trailing
documents. Generic merge traversal shares scalar resolution and preserves typed
key identity, inherited-key bookkeeping, alias accounting and fatal-error order.
The current Linux comparisons pass; heterogeneous diagnostic ordering is bound
to the actual Go binary's type descriptors, not a portable lexical rule.

## Additional genuine capture preparation

`tests/review_boundaries.inputs.jsonl` freezes 82 additional inputs separately
from the original 256. It includes raw JSON strings/keys/surrogates, enclosing
schema errors, invalid timestamp components and explicit TZ environments,
YAML duplicates/coercion/aliases/merge/binary tags, competing ELF identifier
errors and token whitespace/control bytes. Real fixture routes produce short
bodies, malformed gzip/status lines, header/body deadlines, HTTP proxy bypass,
raw SOCKS authentication/relay, CONNECT rejection, a plaintext TLS peer and an
OS-generated connection refusal on a bound non-listening port. DNS failure and
trusted TLS fixture routes remain to be added.

The test-only Go/Rust probes gain matching `http-read`, raw-token, timeout and
production-proxy fixture controls. Production Go methods are unchanged. Each
additional input runs in a fresh process so Go's proxy/Local caches cannot leak
between environment cases. The controller records actual Go twice and actual
Rust once, retains partial bytes and raw process/SOCKS evidence, and compares
complete observations exactly. It creates no expected replies. No additional
case uses the original one-case unordered exception. New inputs are read from
the frozen file, so host gzip-header variation cannot rewrite their bytes.

`tests/yaml_boundaries.inputs.jsonl` separately freezes 94 more inputs for
explicit scalar tags, numeric spellings, binary padding, anchor reuse/cycles,
ordered merges, parser errors and valid/invalid UTF-8 and UTF-16. Both probes
accept a byte-valued configuration input for these cases. No original case or
recorded reply is replaced. The hosted controller requires exact complete
observations and source/input provenance for the additional corpus.

The 56 network inputs remain a separate strict corpus. Another 38 frozen inputs
in `tests/gzip_boundaries.inputs.jsonl` cover compressed HTTP responses and
archives, including malformed headers, dynamic trees, offsets, trailers,
concatenated members and partial output. Captures retain actual Go replies twice
and the actual candidate reply in order, with full source/input/executable
provenance and no expected-output implementation. Capture failures retain
provenance, raw failure output and every completed case. All these cohorts pass
the current Linux run. Separate frozen files add 25 YAML review inputs and 28
numeric merge-key inputs without changing any preceding input or observation.

## Hosted qualification entry points

Run from the repository root in an allocated hosted environment with Rust
1.100.0 and the Go toolchain pinned by go.mod. The controller retains the previous
lockfile, resolves the manifest once on that host, retains the resolved graph,
and uses locked commands afterward. Resolution failure is fatal and preserves
both available lockfile states:

```sh
export RUSTUP_TOOLCHAIN=1.100.0
python3 -B -W error::ResourceWarning rust/reference/verifier-qualification.py --evidence .state/verifier-hosted-fresh
```

The replay command takes the actual built probe path, including `.exe` on Windows
or an explicit shared target directory:

```sh
python -B rust/verify-release-rs/reference/qualify.py --output .state/verifier-hosted-fresh --candidate /absolute/path/to/verify-release-probe
```

The opt-in workflow runs native Linux, macOS and Windows, each x64 and ARM64.
Select a specific host with `--target linux/amd64` (or the corresponding
`linux/arm64`, `darwin/amd64`, `darwin/arm64`, `windows/amd64` or
`windows/arm64` value). The controller rejects foreign Rust, Go, Python or runner
architecture, attributes Cargo's actual `.exe` paths on Windows and retains each
host's source, binary and timezone identity separately. This workflow extension
requires fresh hosted results; the passing Linux run above remains its baseline.

That command captures the pinned Go compiler, source hashes and linked GOROOT
before building fresh Go reference source. The same environment supplies both
executables, and every corpus must retain the same validated timezone identity.
It records the reference twice, executes the
candidate over the unchanged 256 Unix cases (254 on Windows, where the two raw
Unix-path inputs are inapplicable) and the separate 82 review, 94 YAML,
56 network, 38 gzip, one gzip dictionary-boundary, 25 YAML review and 28 numeric
merge-key cases, and fails on
any unequal reply or unstable original except the one
demonstrated empty-inventory input. Only that exact input compares complete
error-message byte multisets with multiplicity; all other reply fields remain
exact. Original observations are never rewritten. It is a strict
paired process controller, not an executed rust-anything SDK bridge/gate. SDK
gate integration/attribution, shadow and benchmark evidence remain outstanding.
Any SDK wrapper must continue to call these real implementations and retain
omitted side effects explicitly; no adapter alone establishes full acceptance.

## Acceptance limits and next work

The technical policy is to preserve Go's supported valid inputs, malformed-input
acceptance/rejection and stable diagnostic bytes. The missing-asset report uses
deterministic Rust order with the exact narrow comparator above. No token
restriction or decoder exception is authorized. Current source repairs adapt
maintained parsers at the 17 demonstrated boundaries and replace ureq with Hyper
so non-ASCII Authorization bytes do not require a string conversion.

Known validation remainders are explicit. The replacement YAML event boundary,
source-derived resolver and byte-valued configuration fields compile and pass
their retained and additional genuine Linux corpora. Transport causes are retained but general
DNS/connect/TLS/malformed-response wording and SOCKS error wrappers are not all
Go-compatible. Local queries now share the application's source-derived Go
timezone implementation, including Windows TZI initialization that ignores TZ,
Unix zone-data fallback and raw abbreviation bytes. Shared timezone code passes
the application's six-host qualification; the verifier call sites currently
have Linux execution evidence only. Fresh native verifier execution must
establish their other-host compatibility. Private review and hosted receipts
retain the exact source identities, failures and repairs.

The owner must preserve the current resolved graph, run native coverage with
the unchanged threshold, complete genuine SDK gates, qualify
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
