---
created_on: 2026-11-30 17:43
last_modified: 2026-11-30 18:03
status: current
---

# Standalone verifier SDK qualification

This record describes the test-only migration boundary for maintainers validating the standalone Rust release verifier. The boundary does not add a product command or a runtime dependency to the delivered verifier.

## Contract

The exported Go `Scenario` accepts one complete existing verifier input envelope serialized as JSON. It invokes the actual managed private Go probe through the real HTTP, archive and process fixtures. The Rust port invokes an actual Cargo-attributed example copied byte-for-byte from the qualified Rust probe and linked to the production verifier library. Fresh processes preserve environment and timezone initialization for each input. Empty adapter input returns a recorded adapter error.

All 580 existing envelopes remain intact: 256 original, 82 review, 94 YAML, 56 network, 38 gzip, one gzip window, 25 YAML review and 28 numeric YAML. The separate empty adapter input makes 581 SDK observations. No frozen corpus or expected output is rewritten.

JSON object serialization is deterministic at this test transport boundary. The exact `assets-multiple-missing` envelope alone permits the existing complete diagnostic-message permutation, with exact bytes and multiplicity checked before serialization. Raw observations and native output are retained before applying that exception. Every other reply field and diagnostic stays exact.

## Attribution and execution

The hosted controller genuinely generates the SDK bridge, records twice, builds, diffs, gates, generates and executes shadow consumers in old/shadow/new modes, and benchmarks. Generated bindings are retained rather than replaced by hand-written substitutes. The managed pure-Go original must match a fresh ordinary cgo-enabled Go build for all 580 product fixtures. The ordinary builder explicitly sets and checks effective `CGO_ENABLED=1`, forces dependency rebuilding with `go build -a`, confirms the linked build setting, and retains partial output on failure.

The opt-in version-three inventory binds original main/native files, exact probe construction, and selected translated JSON, YAML and timezone implementations to actual Go package selection, toolchain or module ownership, fingerprints and target. The size gate counts the complete reachable first-party Rust verifier/timezone Cargo closure plus SDK fixture code, under the unchanged three-times-plus-50 formula. Dependency source credit is limited to the explicit implementations translated by the verifier.

Coverage measures every handwritten production definition in the SDK Rust process adapter at 90% lines and functions. The complete unfiltered compiler export remains available; generated bindings are outside that handwritten adapter claim. The production verifier and shared timezone package retain their separately measured package-wide coverage. Go fixture transport tests validate required inputs, exact stdin/stdout bytes and failed-child diagnostics; the normal root tests, vet and race/coverage gate include that package.

The fixture and qualification controller own native process/server cleanup and retain partial output, raw replies, generated source, original recordings, compiler attribution, source identities and failure receipts. Stage cleanup preserves generated Go shadow bindings, driver sources and intermediate timing files. Failed or cancelled qualifications retain their owned stage and scratch directories with a cleanup receipt; later cleanup requires verified process shutdown. Successful qualifications remove those directories after retaining their text evidence. The benchmark audit requires every product fixture to complete in both warmup and timed passes with its genuine recorded observation; a discarded call error cannot produce accepted timing. Benchmark timings include fresh native processes and real fixtures; they do not establish whole-application performance.

## Run on an authorized hosted runner

```sh
gh workflow run rust-migration.yml --ref fix/4613-native-platform-parity \
  -f verifier_qualification_only=true -f verifier_phase=sdk
```

The reusable workflow installs the pinned toolchains, restores dependency caches, builds the independently reviewed replay tool and runs the complete qualification. Original records, installed tooling, default recipes and application wiring remain outside this staged operation.

## Evidence and remaining validation

The 19 bounded Python controller contracts pass in 0.042 seconds. Cached Rust formatting and whitespace checks pass. Independent source review found no remaining material blocker after the CGO, evidence retention, benchmark audit and cleanup repairs. These source checks establish no native parity. Actual hosted compilation, 581-case SDK replay, genuine gate, shadow, benchmark and adapter coverage remain required. Actual twelve-archive Rust verifier acceptance and final application lift are separate completion gates.

Sources: `rust/reference/verifier-sdk/`, `verifier-sdk-port.rs.txt`, `verifier-sdk-fixture.py`, `verifier-sdk-qualification.py`, `test_verifier_sdk_qualification.py`, `rust/verify-release-rs/reference/qualify.py` and `.github/workflows/rust-verifier-sdk-qualification.yml`.
