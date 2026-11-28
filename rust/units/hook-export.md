---
created_on: 2026-11-28 09:05
last_modified: 2026-11-28 10:01
status: current
---

# Native hook-export boundary

This inventory is for maintainers integrating `HandleHookExport`. The native library passes all twelve genuine migration gates on Linux. Store and cron-file diagnostic contexts preserve raw filename bytes after dependency repair `7c1a5a8`. Application wiring, UI acceptance, and six-platform native acceptance remain open.

## API and observable effects

The production source is `internal/hook/hook.go`; native callers use:

```rust
export::handle_hook_export(
    store: &store_rs::store::Store,
    dir: &std::path::Path,
    options: export::Options<'_>,
    writer: &mut (impl std::io::Write + ?Sized),
) -> Result<(), export::Error>
```

`Options { agent: bool, home: Option<&[u8]> }` supplies environment state explicitly. `None` means home lookup failed or provided no usable value. Store construction, current-directory lookup, stderr ownership and SIGPIPE handling remain with the application. All four native path dependencies disable default features.

| Boundary | Behavior and evidence |
| :--- | :--- |
| Discovery | Calls actual `cronrc_rs::port::raw::find_cronrc`: nearest ancestor regular file, followed regular symlinks, lexical absolute identity, skipped stat failures/nonregular entries. Corpus covers nesting, missing directories, directory/broken/regular symlink entries and relative discovery. |
| Authorization | Calls actual `Store::status` on the discovered file's directory. Snapshot read precedes record reload; reload errors precede a pending read error. Directory replacement of the store retains current records; removal clears them. Corpus exercises malformed, removed, directory and symlink-loop stores and oversize cron files. |
| Display | Calls actual `display_rs::port::path` after successful inspection, preserving warning bytes and separator-bounded home folding. Corpus includes raw Unix bytes, Unicode, quotes, newlines, unset/unclean/foreign/prefix/root home values. |
| Output | Writes exactly once for unauthorized/changed status; returns that writer's actual error/source. Successful short or zero writes remain successful, without retry or flush. Native tests use a custom typed failure and a real read-only file. |
| Quiet cases | Allowed and all other returned statuses are quiet; no discovered file avoids store/writer access. Removing a previously authorized nearest file exercises fallback to the approved fixture fence. No deterministic find/inspect race is injected to manufacture missing/orphan statuses. |
| Persistence | Hook inspection reloads memory but never authorizes or persists records, creates no store lock, installs no crontab, and executes no command. Every observation compares actual store bytes and lock-file existence before/after the hook. Fixture approvals perform real writes before the observation boundary. |
| Errors | `Error::{Discovery, Store, Writer}` retains underlying sources; `raw_os_error()` exposes OS codes and `error_bytes()` delegates diagnostic bytes. `Display` is lossy. Deleted-CWD discovery precedes malformed-store inspection; store errors precede failing writers. |

The exact warning suffixes and prefixes are native byte literals matching production Go. No status, warning, or product error is selected from a fixture's expected result. The optional default bridge executes filesystem scenarios through this native function.

## Original corpus and provenance

The input-only generator creates 104 cases. Two genuine Go recordings precede the native implementation; both recordings and the unchanged `cases.jsonl` have SHA-256:

`340274a1b6a44001b67fe998ecc99769b637b454a3f0fd6642c8ddcb1a2a0dda`

The reference adapter SHA-256 is `21b8a19ba498031e92916e6e94183c6b3645861755dfb0b8abcaba8032ede116`; rust-anything's adapter fingerprint is `c797def69f9800b4`. Its manifest fingerprints only the adapter. A separate private provenance report hashes all ten compiled, imported production Go files and verifies that they equal the pre-port revision. The adapter and originals remain unchanged.

Ordinary fixtures install and approve a real root `.cronrc` fence. Only the two explicit no-file cases omit it. They inspect ancestors and report an obstructing file; replay tests skip those individual cases with its filename instead of accepting its warning. Root coverage temp placement reproduces a real workspace ancestor: 102 cases pass, those two cases skip, and later cases still run. There is no invalid original recording: the original no-file observations were recorded after the adapter verified that no ancestor existed. Linux filesystem diagnostics are explicitly Linux-only recordings.

Migration CLI replay must use a temporary root without an ancestor `.cronrc` so the two explicit no-file observations can execute. The adapter rejects that obstruction rather than returning an expected observation. Repository unit-test temp placement handles the same condition through the required individual skips.

`known-diffs.jsonl` contains exactly one actual malformed authorization JSON reload result, approved by ADR-011. All output bytes, call counts, errno values and mutation observations in that case remain exact. Other warnings and errors have no blanket exception. The unchanged shadow comparator reports this one raw mismatch.

## Validation evidence and limits

| Check | Result |
| :--- | :--- |
| Real build and differential replay | Activated, reviewed `rust-anything`: 104/104, one exact accepted authorization JSON diagnostic, zero unexplained mismatches. Final complete gate repeats the real build and replay. |
| Shadow | All 104 cases pass old/shadow/new replay with no ancestor; shadow calls 104 and reports exactly one approved raw mismatch. Final command times: 0.722/1.161/0.762 s. |
| Go coverage | Race-enabled actual reference package: 90.4%, 141/156 statements. Root coverage temp placement also passes 90.4% in 1.754 s, with the real ancestor named by the two skips. The repository's actual package coverage tool passes its 90% threshold. Production hook package coverage is 96.6% from the earlier combined race run. |
| Rust coverage | Final first-party LLVM instrumentation linked to warm, uninstrumented dependencies covers 227/235 lines (96.60%) and 21/22 functions (95.45%) in 1.454 s. Native and fixture adapter source are included; only generated FFI/wire and tests are excluded. All six integration tests pass, including the actual raw-filename store-error regression. |
| Native tests | Full default tests pass inside the genuine gate. Plain Cargo tests pass four native tests and empty unit/doc harnesses in 0.371 s. |
| Static checks | Final default all-target Clippy passes inside the gate; plain all-target Clippy passes with `-D warnings` in 0.215 s. Formatting and Go vet pass. |
| Plain linkage | `cargo tree --no-default-features -e normal` shows native dependencies. The plain Linux shared library has no defined dynamic symbols; the optional bridge build has its three generated FFI symbols. |
| Size | Genuine gate accepts 365 owned non-generated Rust LOC versus 280 adapter Go LOC, below the unchanged `3 * 280 + 50 = 890` limit. Independently, production HandleHookExport is 33 Go LOC and the native export module is 79 Rust LOC. No extra source attribution or threshold alteration is used. |
| Benchmark | Final real 104-case filesystem bridge measurement takes 2.085 s: Go 3,777,613.19 ns/call, Rust 4,845,344.28 ns/call, original/Rust ratio 0.7796. This includes fixture setup and serialization; it is slower and is not native hook latency. |
| Complete gate | All 12 checks pass in 1.438 s after the final raw-filename test. The unchanged 104-case corpus retains exactly one approved authorization-JSON difference. Bounded parent validation resumed after completed-output cleanup restored capacity within the unchanged whole-task allowance. |

Coverage instrumentation uses Cargo JSON artifact filenames rather than assuming a `deps/` layout. A fresh owned profile directory prevents stale profile mixing. Exported LLVM reports remain available after its owned instrumented rlib, executable and profiles are removed.

## Repaired dependency defect

An actual native probe reproduced invalid authorization-store filename byte `ff` becoming `efbfbd`. A second filesystem regression exposed the same conversion in cron-file read errors. Dependency repair `7c1a5a8` preserves bytes and typed sources through both boundaries. Store and Cronrc pass their genuine gates and first-party coverage after the repair. The hook's native regression constructs the store before corrupting its file, then checks the actual reload error for `ff` and verifies that no warning was written. Original recordings and the sole authorization-JSON exception remain unchanged.

## Parent integration and remaining acceptance

The Linux application now consumes `hook-export-rs` with `default-features = false`, constructs the real store before obtaining the current directory, supplies agent/home state and passes actual stderr. Raw error bytes and SIGPIPE behavior are checked through real executable tests. The [application ledger](application-baseline.md) records 11 passing process tests, full replay with exactly two approved authorization JSON diagnostics, both kill switches, coverage and five blind-reviewed terminal pairs. Six-platform native CI and whole-application completion remain open.

The unit does not implement shell generation, app dispatch, process-level stderr/SIGPIPE policy, named-IANA/custom-ZONEINFO architecture, whole-app acceptance or release publication. The existing hook-generation crate and corpus are untouched. The test adapter's closed-file sink records actual open/close effects, then returns its closed lifecycle error; native propagation also has an independent real OS file-write failure test.

## Exact owned source inventory

| Path | Role |
| :--- | :--- |
| `rust/hook-export-rs/.gitignore` | Ignores migration/build artifacts. |
| `rust/hook-export-rs/Cargo.toml` | Native API, optional bridge, default-disabled native dependencies. |
| `rust/hook-export-rs/Cargo.lock` | Genuine Cargo lockfile. |
| `rust/hook-export-rs/README.md` | Native consumer contract and activation limit. |
| `rust/hook-export-rs/cases.jsonl` | Unmodified 104-case original observations. |
| `rust/hook-export-rs/known-diffs.jsonl` | One actual approved authorization JSON diagnostic. |
| `rust/hook-export-rs/recorded-from.json` | Generated original adapter fingerprint. |
| `rust/hook-export-rs/rust-anything.json` | Generated genuine Go bridge manifest. |
| `rust/hook-export-rs/src/entry.rs` | Native/optional-bridge boundary. |
| `rust/hook-export-rs/src/export.rs` | Actual native HandleHookExport implementation. |
| `rust/hook-export-rs/src/port.rs` | Input-driven real filesystem/native bridge adapter. |
| `rust/hook-export-rs/src/lib.rs` | Unmodified generated optional FFI/JSON dispatcher. |
| `rust/hook-export-rs/src/wire.rs` | Unmodified generated optional wire helpers. |
| `rust/hook-export-rs/tests/contracts.rs` | Real-store, writer, source, discovery and corpus contracts. |
| `rust/hook-export-rs/go/go.mod` | Bridge/shadow module with actual production dependency. |
| `rust/hook-export-rs/go/go.sum` | Go dependency integrity metadata. |
| `rust/hook-export-rs/go/hookexport.go` | Generated real Rust Go wrapper. |
| `rust/hook-export-rs/go/shadow/hookexport.go` | Unmodified generated old/shadow/new comparator. |
| `rust/hook-export-rs/go/shadow/hookexport_test.go` | Exact originals/known-diff replay and skip policy. |
| `rust/reference/hook-export/hook_export.go` | Genuine production Go Store/HandleHookExport adapter. |
| `rust/reference/hook-export/hook_export_test.go` | Production replay, checked setup failures and ancestor skips. |
| `rust/reference/hook-export-inputs.py` | Deterministic input-only generator. |
| `rust/reference/hook-export-inputs.jsonl` | 104 input descriptions without expected results. |
| `rust/units/hook-export.md` | This boundary/evidence ledger. |

Private execution receipts, original duplicates, source hashes, command logs/timings, allocation audits, cleanup receipts and resumable checkpoints live under `.state/`. The worker handed back without source publication; the parent owns qualified integration and application wiring. Final coverage scratch peaked at 5,640,192 allocated bytes and was removed after reports were retained; normal incremental state remains.
