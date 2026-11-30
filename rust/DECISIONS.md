---
created_on: 2026-11-25 07:38
last_modified: 2026-11-30 09:30
status: current
---

# Accepted migration decisions

These decisions govern the complete Rust rewrite. The user approved the corrected [proposal](research/migration-plan.md) and first unit on 2026-11-25, with continuation through validated completion.

## ADR-001: Standalone Rust runtime and retained dashboard
Status: accepted (2026-11-25)
Context: The existing application includes a CLI, system-crontab integration and an embedded React CRUD dashboard.
Decision: Port all Go application and build-helper behavior to Rust. Keep the existing @alexgorbatchev/shadcn frontend and embed its assets in the executable. Keep Go source as reference.
Consequences: The delivered runtime needs no Go, Bun or Node process. A second scheduler and frontend rewrite are outside scope.

## ADR-002: Preserve observable contracts
Status: accepted (2026-11-25)
Context: Commands, shell integration, existing state and dashboard clients depend on current behavior.
Decision: Preserve CLI arguments/flags/defaults/env, errors and exit codes, help tree and width behavior, generated commands, raw authorization hashes, config/history/store formats, cron grammar/descriptions and HTTP/security contracts. Match stable bytes exactly.
Consequences: Normalize only demonstrated timestamps, random tokens and invocation paths in characterization. Any other intentional difference requires a user decision. No silent state migration or reapproval.

## ADR-003: Rust dependency direction
Status: accepted (2026-11-25)
Context: There are Rust candidates for parsing, HTTP and serialization, but no proven exact help/cron-description replacement.
Decision: Use clap, Axum/Tokio, Serde and suitable native platform primitives. Validate croner/cron-descriptor candidates before selecting them; preserve help rendering and cron semantics with explicit tested adaptation where needed.
Consequences: Lock actual versions and verify unfamiliar APIs. Do not claim parity or an MSRV before executable evidence. Escalate an adapter that becomes an independent parser or cannot match the corpus.

## ADR-004: Genuine gates and explicit omitted behavior
Status: accepted (2026-11-25)
Context: rust-anything 4.1.0 cannot bridge several original APIs, and a partial gate omits behavior.
Decision: Use test-only data wrappers around real Go APIs and real Rust implementations, plus native/subprocess/app checks. Inventory source methods, excluded exports and side effects in each unit ledger. The first unit includes both Path and Error formatting.
Consequences: A gate covers only its recorded boundary. No omitted behavior counts as done. Prove adapter feasibility; stop a unit if genuine gating cannot be achieved. No Go adapter ships in the final binary.

## ADR-005: Continue through validated waves
Status: accepted (2026-11-25)
Context: The user requested completion and selected approval through completion.
Decision: Continue automatically through passing units and waves, including routine task-owned commits and pushes. Pause only for material contract/architecture choices, failed mandatory gates or external validation blockers.
Consequences: Routine unit/wave approvals are waived. This does not waive tests or accept behavior differences.

## ADR-006: Cutover and platform scope
Status: accepted (2026-11-25)
Context: Existing releases target Linux/macOS/Windows on amd64/arm64.
Decision: Preserve all six release targets and their version/archive contracts. Switch the default build to Rust only after genuine unit gates, complete CLI/HTTP replay at 100%, zero Go fallbacks, coverage, capacity, daemon, native-platform and UI evidence pass.
Consequences: Native tests supplement compilation. Missing evidence keeps dependent acceptance open. Do not publish a new tagged release or alter the installed development override.

## ADR-007: Source-derived cron behavior
Status: accepted (2026-11-28)
Context: Tested Rust cron libraries disagree with the original grammar, diagnostic precedence and English descriptions.
Decision: Port the original grammar and English formatter to Rust with their required license notices and attribution.
Consequences: Preserve recorded behavior except the explicitly accepted description-error change in ADR-008. Go remains a test reference only.

## ADR-008: Report invalid month descriptions without crashing
Status: accepted (2026-11-28)
Context: The original English formatter panics for a question mark in the month field.
Decision: Return a description error for this input.
Consequences: Retain the original panic recording and describe the exact authorized Rust result in the migration known-difference inventory.

## ADR-009: Attribute actual original implementation source
Status: accepted (2026-11-28)
Context: Genuine Go adapters call production implementations whose lines the upstream migration size gate omits.
Decision: Activate the independently reviewed opt-in source inventory, validating actual selected first-party Go files, mapped exports and recording fingerprints.
Consequences: Keep the three-times-plus-fifty limit unchanged, exclude test and ignored files, and fail closed on invalid or stale provenance. Attribution proves source selection, not platform execution or behavioral coverage.

## ADR-010: Native hosted migration checks
Status: accepted (2026-11-28)
Context: Cross-compilation cannot establish native file locking, process and filesystem behavior for all release platforms.
Decision: Use GitHub-hosted Linux, macOS and Windows runners on both x64 and ARM64 for native migration checks.
Consequences: Verify actual runner architecture and execute platform contracts before accepting a target. Preserve normal release publication limits.

## ADR-011: Native Rust authorization serialization
Status: accepted (2026-11-28), supersedes ADR-002 only for authorization JSON and timestamp library semantics.
Context: Go and Rust serialization libraries differ on malformed Unicode, JSON acceptance, timestamps and diagnostics in authorization data.
Decision: Accept Rust library JSON and timestamp behavior for the authorization store.
Consequences: Record exact authorized differences against unchanged Go observations and document the resulting behavior. Preserve authorization hashes, approval rules, locking and transaction behavior. Configuration and run-history compatibility remain exact under ADR-002.

## ADR-012: Library timezone lookup for direct descriptions
Status: accepted (2026-11-29), supersedes ADR-002 only for named-zone lookup, custom timezone files and their diagnostics in direct schedule descriptions.
Context: Go's timezone loader has distinct TZif, ZIP and fallback behavior that requires a separate parser port to reproduce exactly.
Decision: Accept maintained Rust-library timezone behavior. Use Jiff's bundled IANA database by default and its directory database reader for nonempty `ZONEINFO` overrides.
Consequences: Record exact observed differences against genuine Go results. Custom ZIP archives are not supported by this reader. Preserve original five-token and Sunday-normalization precedence, portable empty/UTC/Local and lexical-name diagnostics, cron grammar/prose, and ordinary `.cronrc` timezone environment assignments. This lookup validates direct description prefixes; it adds no scheduler or timezone arithmetic.

## ADR-013: Managed original executable provenance
Status: accepted architecture (2026-11-29), implementation and activation pending validation.
Context: Dashboard characterization invokes the original Go main package as a process; direct-import source attribution cannot qualify it.
Decision: Extend the migration tool with an opt-in managed executable/provenance mode rather than extracting the Go HTTP implementation.
Consequences: The tool must own the original build and execution lease, validate complete build-input/toolchain provenance and recording freshness, and retain the existing size formula and direct-import behavior. Native SDK inputs and external shadow execution require explicit validated coverage. Architecture approval does not establish implementation acceptance or authorize activation before review.

## ADR-014: Bounded managed Go reference controls
Status: agent implementation decision (2026-11-30), validation pending.
Context: The application under test must remain comparable with its ordinary cgo-enabled Go build. Closing native compiler, SDK and linker provenance would add a separate subsystem to the migration tool. The user's current operating instructions require the agent to decide internal technical choices while preserving intended behavior.
Decision: Use a managed pure-Go reference for the migration gate. Before accepting it, compare its complete dashboard observations with a freshly built ordinary cgo-enabled Go control from the same source. Retain existing recordings and require two identical fresh originals. Keep managed cgo builds explicitly rejected until their provenance is qualified.
Consequences: This changes test-build plumbing, not runtime dependencies or accepted dashboard behavior. A mismatch fails qualification; no behavior waiver or native SDK claim follows from this decision. The standalone application still requires no Go runtime.

## ADR-015: Complete internal compatibility repairs without new waivers
Status: agent implementation decisions (2026-11-30), implementation and acceptance pending.
Context: The current operating instructions require the agent to resolve implementation choices already settled by the compatibility contract and existing gates. Earlier unanswered architecture questions did not constitute user decisions.
Decision: Preserve Go's existing history timezone behavior through a narrow compatible decoder and local-source lookup. Preserve stable published-release verification behavior through maintained parser adaptation and a transport that carries existing raw authorization header bytes. For the single demonstrated unstable missing-asset diagnostic, compare complete messages and multiplicity without imposing Go map iteration order. Keep every other byte/status comparison exact. Preserve the application-owned dispatcher and real dependency features during staged lift. Keep the three-times-plus-fifty size allowance unchanged.
Consequences: These are agent implementation choices, not additional user-approved differences. They supersede the implementation-question escalation language in ADR-003 and ADR-005 where the user's current decision rule applies. Product behavior changes, substantial scope/cost changes and destructive actions still require a user decision. Existing failing tests, native execution, coverage and lift gates remain mandatory; no choice alone establishes acceptance.
