---
created_on: 2026-11-28 11:30
last_modified: 2026-11-30 11:04
status: current
---

# Native dashboard HTTP boundary

This ledger is for maintainers integrating the native dashboard server. The [managed qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46484106733) at `271c9bb` passes the complete 140-case bridge, all twelve gates and 140 actual shadow calls with zero mismatches. Both fresh originals match ordinary cgo-enabled Go byte for byte; all six old/shadow/new/reference observations share SHA-256 `523a1dfa21808e43538cd5c0175e27289b752a7542012ab55dd2356ee86f686f`. Original recording takes 143.488 and 135.203 seconds; the gate takes 82.097 seconds. Size accounting measures 859 Rust and 355 actual Go lines under the unchanged limit.

Default and bridge-disabled native tests and strict Clippy pass. Four independent HTTP controls each pass all 337 requests with no skips: ordinary Go, managed Go, default Rust and plain Rust. These example-server reports do not measure application fallbacks. Separately, [assembled application coverage R5](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46488959751) at `daee15e` passes 337/337 HTTP requests with zero application fallbacks. The fixture benchmark measures Go 3,955,579.6 ns and Rust 469,275.93 ns; this is a fixture/process measurement, not a whole-application speed result.

Qualification covers a pure-Go managed reference on Linux after exact ordinary-Go comparison. Managed cgo builds are explicitly rejected; native SDK provenance is not qualified. Installed tooling, default builds and canonical historical 75-case observations remain unchanged. Final application lift must refresh its own genuine recordings and complete native platform, release and final-source acceptance. The preserved earlier failures below are evidence for their stated revisions, not current blockers of the passing managed run.

## Earlier qualification evidence

The first [managed-reference qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46480541878) builds and tests the reviewed replay tool successfully. Two fresh managed recordings agree byte-for-byte on all 140 inputs, and every observation matches a fresh ordinary cgo-enabled Go executable. Both references independently pass all 337 original HTTP requests. The genuine Rust bridge matches 139/140: POST with `Range: bytes=0-1` and a nonmatching `If-Range` returns 200/full content instead of Go's 206/two bytes. The native repair now applies `If-Range` only to GET and HEAD, following Go's `checkIfRange`; a regression covers GET, HEAD, POST, PUT and DELETE status, headers and actual body bytes. Original inputs and observations are unchanged. Formatting and source inspection are the only checks for this repair so far; its fresh hosted build, replay, feature modes, coverage and final visual acceptance remain required. This is not unit acceptance or installed-tool activation.

This ledger is for maintainers integrating the native dashboard server. The hosted native Linux qualification at `0034e2cb6c1243333eee4c6f5cde73a46251affc` passes all 337 requests against fresh Go, default Rust, plain Rust and instrumented Rust, including the updated embedded frontend. Plain tests, both strict Clippy modes and formatting pass. Default and instrumented tests fail the preserved 75-case SDK recording's old JavaScript filename; no golden output is edited or failure waived. First-party coverage is 638/676 lines (94.38%) and 65/71 functions (91.55%); native coverage is 556/592 lines (93.92%) and 59/65 functions (90.77%). [The complete hosted run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46314379827) retains the exact source identities and command results. The complete migration gate, extended original recording, shadow replay, benchmark and other native hosts remain pending. The unit is not accepted for standalone cutover.

The frontend clears a successful save confirmation when a source or task edit changes the draft, while preserving request errors and deletion results until the next action. Bun rebuilt the embedded JavaScript and index HTML; TypeScript checking passes. Four genuine Go HTTP recordings agree on all 337 requests, including two with the original portable manifest. Only the generated script URL and actual HTML/JavaScript observations changed; all 300 trap requests remain unchanged. The actual hosted stripped application supplied 34 matched browser/terminal screenshots: 32 are byte-identical to the original, with the two remove-draft frames intentionally omitting the stale confirmation. Four help text captures also match exactly, and all 26 measured browser states have no horizontal overflow. All 21 real browser interaction checks pass, including draft changes, edit/cancel, actual API validation errors, revision conflicts and deletion results. Independent blind review inspected all 40 final matched/focused screenshots and found no confirmed visual defect. Browser/server cleanup leaves zero fallback or crontab calls and removes the isolated fixture. These results establish visual acceptance for the captured Linux layouts and theme, not formal accessibility compliance or six-platform acceptance. The earlier 75-case bridge recording remains preserved and stale; its static HTML expectation must be genuinely refreshed through the separately blocked managed-reference recording workflow. Its regression remains enabled.

The parent resumed acceptance after the user approved the managed original-build architecture and cleanup restored capacity under the unchanged 5 GB ceiling. The managed tool remains under implementation and must be independently qualified before activation. Ordinary Go adapter tests now build the actual production CLI offline in invocation-owned scratch when no `DASHBOARD_GO_REFERENCE` is supplied. They resolve the module-selected Go installation before setting local toolchain mode; applying local mode to the PATH launcher had selected Go 1.26.2 instead of the project's Go 1.26.11. Repository discovery no longer assumes temporary files lack a repository ancestor: that one negative subtest skips while naming the actual `go.mod`; the deleted-working-directory case still executes on Unix. The final repaired adapter passes race tests at 94.0% coverage in 2.524 seconds and vet in 0.115 seconds. Earlier normal root tests pass in 47.303 seconds without a supplied executable; the root coverage gate also passes with every Go package above 90%. The final toolchain-selection edit has targeted validation; aggregate checks will repeat before candidate publication. These test-setup repairs do not qualify managed provenance or supersede the pending native runtime checks below.

## Current application candidate and hosted qualification

The migration application's dashboard route now uses this library with bridge features disabled. It constructs the store before validating or binding the port, preserves signed port diagnostics, registers the interrupt handler before publishing the URL and propagates output failures before serving. The default remains 8080; zero selects an available port. `RUST_ANYTHING_UNIT_DASHBOARD=original` restores the Go route during comparison. The default project build and installed application remain Go. The application candidate is not migration acceptance.

The manual [dashboard workflow](../../.github/workflows/rust-dashboard-qualification.yml) runs the [qualification controller](../reference/dashboard-qualification.py) on native Linux x64. The migration dispatcher selects it with `dashboard_qualification_only=true`. It builds an attributed current Go reference, compares all 337 unchanged HTTP requests against Go and both Rust feature modes, runs formatting, strict Clippy, native tests and first-party 90% line/function coverage. Independent checks retain their results even if replay-tool reproduction fails. Original corpora and reports are copied into invocation-owned scratch. The ordinary Go build does not establish the native SDK provenance required by the separate managed-reference gate; the 140-case bridge recording, genuine gate and other native hosts remain pending.

The application has four process regressions for invalid signed ports, store-error precedence, bind collision, the actual embedded HTML and interrupt shutdown. The lock regression holds the store lock with an external descriptor, starts an authenticated mutation and a serialized API read, proves static serving remains responsive, and requires successful interrupt shutdown while the external lock remains held. Runtime shutdown does not add an unbounded wait for a blocking store mutation after the server's five-second connection bound. Windows handles both Ctrl-C and Ctrl-Break, matching the original interrupt mapping. All four Linux application dashboard tests pass in the assembled hosted run at `0034e2c`; Windows execution remains pending. The ordinary Go precommit suite passes in 47.278 seconds and vet in 0.674 seconds, with owned subprocesses reaped and no temporary fixtures remaining. Earlier receipts below apply to their recorded snapshots.

## Native API and parent wiring

Native consumers depend on `dashboard-rs` with `default-features = false`. The native dependencies on Store, Cronrc, Config and Filelock also disable their bridge features. The public entry point is `dashboard_rs::dashboard`:

```rust
Server::bind(store: store_rs::store::Store, port: u16).await -> std::io::Result<Server>
Server::url(&self) -> &str
Server::write_url(&self, output: &mut impl std::io::Write) -> std::io::Result<()>
Server::local_addr(&self) -> std::io::Result<std::net::SocketAddr>
Server::serve(self, shutdown: impl Future<Output = ()>).await -> std::io::Result<()>
Dashboard::new(store: store_rs::store::Store, token: String) -> Dashboard
Arc<Dashboard>::router(self) -> axum::Router
```

The application owns CLI argument validation, store selection/construction, output-error rendering, signal/context cancellation and exit status. Construct the actual store before binding, bind loopback, call `write_url`, then call `serve` with the application's cancellation future. Propagate output failure before serving so the listener drops. The command's default port remains 8080; zero requests an available port. The library itself reads no configuration or command environment variable. The example supports the existing HTTP replay transport only and does not replace the application's argument parser.

## Original functions and observable effects

The original production file is `cmd/cron-person/dashboard.go`. It has no exported functions, so generic rust-anything analysis cannot bridge it directly. The native implementation uses the actual qualified Store/Cronrc/Filelock libraries and shared Config JSON helpers, rather than duplicating their implementations.

| Original surface | Native behavior and evidence |
| :--- | :--- |
| `dashboardAssets` | Four build-generated assets are compiled using `include_bytes!`: index HTML, JS, CSS and third-party notices. Both implementations embed the same React/shadcn bundle, including the save-confirmation correction. No Go process is used when serving Rust. |
| `newDashboardCommand` | `Server::bind` binds IPv4 loopback, obtains 20 random bytes and encodes a 32-character base32 token. `write_url` writes the URL and flushes. Native tests exercise an actual ephemeral listener, bind collision, write failure, flush failure, real HTTP, idle-connection shutdown and listener closure. CLI dispatch and context/signal policy remain with the parent. |
| `dashboard.handler` | Security headers cover every response. API requests add `Cache-Control: no-store`, check token before Origin and serialize API operations. Static serving preserves the recorded redirect, MIME, HEAD, cache-precondition and range behavior. The full 337-request replay uses the real native listener. |
| `dashboard.api` directory listing | GET lists actual store records and emits Go-compatible HTML-escaped JSON. |
| `dashboard.api` document read | GET requires an absolute directory, inspects actual store/filesystem state and returns content, SHA-256 revision and status. Query parsing preserves first-value selection, percent decoding, plus-as-space and invalid-pair handling. Invalid UTF-8 content uses the shared Go replacement behavior. |
| `dashboard.api` mutation decode | PUT/POST/DELETE accept the first JSON value through a one-MiB reader, preserve trailing-value behavior, field order, duplicate/case-folded fields, null treatment, typed diagnostics and original JSON encoder escaping. The shared syntax helper receives `main.dashboardDocument`, never `config.Config`. ADR-011 does not waive HTTP request JSON or response behavior. |
| Revision check | Store inspection precedes hash comparison. A stale revision returns 409 without mutation. Two simultaneous updates with the same revision commit exactly once and leave no temporary file. |
| Approval and denial | POST accepts only `allowed` or `denied` and executes actual Store writes. Store failure propagates and blocks deletion. |
| Deletion | Lstat rejects symlinks and nonregular files; authorization is revoked before removing the file. Native tests verify that failed revocation preserves the file and symlink targets remain unchanged. |
| New-file creation | Cronrc validation precedes exclusive file creation; Unix permissions are 0600. Invalid cron and missing parent directories leave no new document. |
| Existing-file replacement | Lstat requires a regular file. A same-directory temporary file is written and explicitly closed; write/close failures retain their order. Permissions are copied before atomic rename, and RAII removes the temporary path on failure. A replacement retains the existing 0640 mode in a native test. |
| Failure diagnostics | Store uses `error_bytes`; file operations use qualified Filelock diagnostics with the actual operation/path. Native syscall tests check rename context and raw filelock error propagation. Temporary allocation names remain nondeterministic like Go. |
| HTTP lifecycle | Hyper HTTP/1 connections use a five-second header timeout. Shutdown closes the listener, requests graceful connection shutdown, waits up to five seconds, then aborts/drains remaining owned connection tasks. The shutdown future and request cancellation do not install a scheduler or execute cron commands. |

File output and rename fault paths that require racing a real filesystem or unavailable OS fault injection are not all exercised. Linux permission and symlink tests are not native evidence for Windows or macOS. Generic HTTP server behavior beyond the recorded requests, especially platform-specific malformed-wire and resource-exhaustion behavior, is not claimed as proven.

## Genuine reference boundary and corpus

The exported Go `Scenario(string) (string, error)` adapter creates checked, invocation-owned fixtures and starts the actual original binary selected by `DASHBOARD_GO_REFERENCE`. It invokes `--store <fixture>/allowed.json dashboard --port 0`, consumes the actual emitted URL/token, sends real HTTP requests without following redirects, captures responses and kills/waits its owned server. It contains no copied production handler or expected-result selector. A synchronized stderr buffer prevents a subprocess-startup data race found by the ordinary Go race check.

The reference binary is built from `./cmd/cron-person` with `go build -o .state/dashboard-native-4417-go ./cmd/cron-person`. The build receipt is `.state/dashboard-native-4417/original-build.json`. That executable is test-only; the native Rust server never invokes it.

The initial 75-case original corpus was recorded twice byte-identically. Both retained originals and `rust/dashboard-rs/cases.jsonl` have SHA-256 `af8aafe95593e939d48551bf484ad87c9fa95e597401eb20ea9f7a9683eba328`. These observations remain unchanged. The input-only generator extends the same first 75 cases to 140 cases with static preconditions/ranges, HTTP method/path cases, request JSON diagnostics and a malformed fixture description. Fresh original recordings of the extension remain pending. No expected original result is fabricated from Rust output.

The separate full HTTP corpus retains all 337 recorded requests against the real native example. Its frontend refresh changes only the generated script URL, HTML body and JavaScript body, recorded from actual Go four times. The original portable manifest and unrelated replay report are preserved. Multipart responses contain an actual random boundary and are independently checked semantically by native tests; no corpus normalizer is added.

## Source attribution blocker

`source-attribution.json` names only `cmd/cron-person/dashboard.go`, fingerprint `b32f229c0d34e9c0`, as the original application surface exercised through `Scenario`. The installed reviewed tool rejects it because the adapter does not directly import the `main` package, which Go cannot import. The retained rejection is `.state/dashboard-native-4417/gate-attributed.stdout`; direct generic bridging also fails because that production file exports no functions.

The parent owns a narrow, inactive subprocess-build provenance proposal. Until a reviewed implementation can build and fingerprint the actual selected executable/package and establish source freshness, attribution and the genuine final gate remain blocked. No unrelated command file is counted, no adapter copy is substituted, and no threshold is changed. Original adapter freshness must also be renewed after the later header support and stderr race repair.

## Validation receipts

Commands run from the repository root. Python launchers use `uv run --no-project python`; the shared `.venv` remains untouched. `dashboard-native-check.py <receipt-name> <command...>` saves exact stdout, stderr, exit and wall duration under `.state/dashboard-native-4417/`.

| Check | Latest executed result |
| :--- | :--- |
| Full original HTTP replay | `rust-anything app replay rust/http-baseline --build 'bun ../reference/http-run.mjs ../../.cache/rust-source-attribution-target/debug/examples/server {port}' --json`: 337/337, zero differences, 1.435696 s. This uses a real native server, not an adapter-only router. |
| Rust default tests | `cargo test --manifest-path rust/dashboard-rs/Cargo.toml --locked --offline --message-format=json`: one syscall unit test, six native integration tests and two replay tests pass, 0.522092 s. |
| Rust plain tests | Earlier `--no-default-features` tests pass, 1.262773 s; later added helper/output/static test changes require a final repeat. |
| Default static checks | `cargo clippy --manifest-path rust/dashboard-rs/Cargo.toml --all-targets --locked --offline -- -D warnings` passes, 0.604917 s. Formatting is applied. Final plain Clippy remains pending. |
| First-party Rust coverage | Bounded first-party LLVM instrumentation covers 633/673 lines (94.05646%) and 63/69 functions (91.30435%), 1.311011 s. Exact four source hashes, full export and totals are retained. Generated FFI/wire, tests and dependency sources are excluded; native runtime, document/static behavior and scenario adapter are included. |
| Ordinary Go adapter coverage | `go test -race -coverprofile=.state/cronrc-parent-timezone-20261129/dashboard-toolchain-final.cover ./rust/reference/dashboard-native` without a supplied executable: 94.0%, 2.523582 s. The current 140 input-only scenarios and fixture/startup/transport failures execute against actual Go. Final durable differential recording remains pending. |
| Go static checks | `go vet ./rust/reference/dashboard-native` passes, 0.114817 s. |
| Initial genuine differential replay | All 75 original observations match after the verified ServeMux 307 and Go JSON HTML-escaping corrections. This is preliminary; it predates the extended corpus and final original freshness. |
| Complete acceptance | Final 140-case original recordings, release bridge build, differential replay, old/shadow/new, benchmark, size/provenance gate and plain-linkage check remain pending. No performance improvement or native cross-platform acceptance is asserted. |

Coverage links only the unit's instrumented first-party code against warm dependency artifacts selected from Cargo JSON. Its measured owned transient outputs peak at 67,858,432 allocated bytes. They are removed after retaining the coverage JSON, source hashes, merged profile and cleanup receipt. Normal incremental state is retained.

A subsequent real-HTTP probe using the already-built original and native servers reproduces two signed-integer overflow discrepancies: `Range: bytes=9223372036854775808-` has the wrong 416 diagnostic/header in Rust, and `bytes=0-9223372036854775808` incorrectly returns 206. The original returns 416 `invalid range` for both. The source repair parses both bounds as nonnegative signed 64-bit values and rejects a negative-zero suffix spelling, following the actual Go `net/http` parser. Three range regressions and nine GET/HEAD/POST input scenarios are added. Formatting passes; all preceding source-dependent Rust checks, coverage and HTTP replay require rerunning after the artifact stop is lifted. The earlier exact source hashes remain retained rather than being replaced with unexecuted claims.

## Artifact reservation and resumable work

The initial attributable reservation is 350,000,000 bytes within the unchanged whole-task 5,000,000,000-byte allowance. Corrected inode accounting finds 369,991,680 bytes of retained Rust closure plus 32,456,704 bytes of uniquely owned ignored artifacts at the final audit. Those ignored artifacts include the 15,249,408-byte actual original Go executable, 12,709,888 bytes of generated migration-driver files and retained evidence. The 29 owned source files total approximately 207 KB. Combined retained allocation is approximately 402.7 MB; the conservative combined transient peak is approximately 470.6 MB. Initial accounting omitted separate Cargo incremental directories and ignored migration-driver files, understating ownership. The exact closure and ignored-artifact maps are retained, and no allowance expansion is assumed.

Completed owned executables were previewed, checked for open consumers and removed through the disk-cleanup workflow, reclaiming 56,352,768 allocated bytes. Normal incremental directories and shared dependencies remain. No reservation expansion is assumed and nothing further is removed while the parent maps shared ownership/consumers.

The parent confirms the whole-task allocation is still over its cap after retiring completed outputs and publishes the budget and architectural reference-boundary decisions for the user. All dependent builds and further probes stop. The final handoff resource audit finds no owned server processes or owned fixture directories. This worker hands back the candidate blocked/inactive and releases only its own claim, retaining source, original observations, reports, ordinary incrementals and dependencies.

Resume only after the parent resolves allocation and the original reference architecture: use the reviewed genuine reference boundary; record both genuine original copies; run final build/diff/old-shadow-new/bench/gate; repeat both feature-mode checks and prove no bridge symbols; repeat coverage and unchanged HTTP replay against the final range-parser source. The parent owns browser acceptance, application wiring, shared maps and publication. The source-only SHA-256 manifest is `.state/dashboard-native-4417/manifest.json`; exact ignored artifacts and resource audit are adjacent.

## Exact owned source inventory

| Path | Role |
| :--- | :--- |
| `rust/dashboard-rs/.gitignore` | Generated build/migration ignore rules. |
| `rust/dashboard-rs/Cargo.toml` | Native library and optional genuine bridge dependencies/features. |
| `rust/dashboard-rs/Cargo.lock` | Locked actual Cargo dependency graph. |
| `rust/dashboard-rs/README.md` | Native consumer usage and API. |
| `rust/dashboard-rs/NOTICES.md` | Copyright and BSD terms for adapted Go HTTP behavior. |
| `rust/dashboard-rs/cases.jsonl` | Unchanged initial 75 original observations. |
| `rust/dashboard-rs/recorded-from.json` | Initial genuine recording fingerprint; final freshness pending. |
| `rust/dashboard-rs/rust-anything.json` | Generated genuine Go bridge manifest. |
| `rust/dashboard-rs/source-attribution.json` | Inactive actual dashboard source selection. |
| `rust/dashboard-rs/src/entry.rs` | Native API and optional bridge boundary. |
| `rust/dashboard-rs/src/dashboard.rs` | Actual native HTTP server, API, filesystem transactions and lifecycle. |
| `rust/dashboard-rs/src/document.rs` | Actual HTTP document JSON encoding, decoding and query handling. |
| `rust/dashboard-rs/src/assets.rs` | Compile-embedded assets, redirects, static preconditions/ranges. |
| `rust/dashboard-rs/src/port.rs` | Real native fixture/router scenario boundary for the generated bridge. |
| `rust/dashboard-rs/src/lib.rs` | Tool-generated optional FFI dispatcher; formatted without semantic edits. |
| `rust/dashboard-rs/src/wire.rs` | Tool-generated optional wire helpers; formatted without semantic edits. |
| `rust/dashboard-rs/examples/server.rs` | Real loopback native server for unchanged full HTTP replay. |
| `rust/dashboard-rs/tests/native.rs` | CRUD, security, JSON, filesystem, concurrency, static and network lifecycle tests. |
| `rust/dashboard-rs/tests/replay.rs` | Initial real corpus replay and invalid fixture/request errors. |
| `rust/dashboard-rs/tests/support/errors.rs` | Actual syscall/path-error regression called from the native module. |
| `rust/dashboard-rs/go/go.mod` | Generated Go bridge module. |
| `rust/dashboard-rs/go/dashboard.go` | Generated real Rust bridge wrapper. |
| `rust/reference/dashboard-native/dashboard.go` | Actual-original-executable HTTP adapter. |
| `rust/reference/dashboard-native/dashboard_test.go` | Ordinary Go race/coverage, real original replay and injected boundary failures. |
| `rust/reference/dashboard-native-inputs.py` | Stable input-only corpus extension generator. |
| `rust/reference/dashboard-native-inputs.jsonl` | 140 input-only scenarios. |
| `rust/reference/dashboard-native-check.py` | Exact timed command receipt helper. |
| `rust/reference/dashboard-native-budget.py` | Baseline and inode-deduplicated closure accounting. |
| `rust/reference/dashboard-native-coverage.py` | Bounded first-party LLVM instrumentation/export/cleanup controller. |
| `rust/units/dashboard.md` | This acceptance and integration ledger. |

The crate `target` symlink points at the existing shared migration target and is ignored. Private originals, executable build receipts, Cargo JSON logs, coverage exports, closure maps, exact cleanup manifests and worker/session checkpoint remain in uniquely owned ignored `.state/dashboard-native-4417*` paths. No source commits or pushes are made by this worker.
