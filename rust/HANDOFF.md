---
created_on: 2026-11-25 07:38
last_modified: 2026-12-26 20:25
status: current
---

# Rust integration reference

This reference records the standalone application's build and acceptance contracts
for contributors. Development commands, CI and release packaging use Rust. The
original Go application and reference adapters remain independent comparison
oracles; they are not runtime dependencies.

## Build and start

`just build` produces `bin/cron-person` (`bin/cron-person.exe` on Windows).
`just run [args...]` builds and runs it; `just run-ai [args...]` enables agent
output. Run `just run dashboard` and open the printed URL, including its session
token fragment. The server binds to `127.0.0.1:8080` by default and embeds the
existing React/shadcn assets. `--port 0` selects an available port.

Build prerequisites, scoped checks and explicit Go reference commands are in
[`AGENTS.md`](../AGENTS.md). Runtime startup requires neither Go nor Bun.
Installation overrides and tagged releases are separate operations.

## Acceptance

- [Final development and coverage qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46646979549)
  passes on native Linux, macOS and Windows, each x64 and ARM64. Every host builds
  and starts with Go and Bun absent, runs native tests and strict Clippy. POSIX
  hosts execute the persistent 556-case comparison corpus; Windows executes its
  portable CLI and process contracts.
- The same run passes original Go tests, vet, race/per-package coverage, all
  twelve library coverage gates, controllers, frontend checks and the actual
  dashboard HTTP replay. Application replay accepts 538 exact observations and
  eighteen exact approved differences; HTTP matches 337/337 without fallback.
  Application first-party coverage is 3,544/3,737 lines (94.84%) and 342/373
  functions (91.69%). Dashboard coverage is 563/593 lines (94.94%) and 59/65
  functions (90.77%).
- [Final archive qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46646956629)
  passes native stripped/LTO builds, real startup, notices and packaging on all
  six hosts. Both production verifiers accept all twelve archive aliases and
  their checksums. Foreign executables are inspected without execution.
- [Security and distributed skill validation](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46647578938)
  passes Rust advisory checks, three-platform Go vulnerability analysis,
  workflow validation and the pinned agent-skill validator.
- [Actual application lift](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46629640670)
  passes converter tests, strict Clippy and the actual project transaction. Its
  hash-verified source export preserves literal fixture inputs and embedded
  assets while removing generated Go bridges and the original-runtime dispatcher.
- [Standalone verifier](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46548140616)
  passes six native hosts. [SDK parity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46587721759)
  passes 581 exact comparisons, genuine gates, shadow and benchmark. This fixture
  boundary is slower than Go (0.66147x); it is not an application speed claim.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46620507395)
  passes fifteen paired workloads at 10/100/1000 directories with equal
  observations and zero fallbacks. At 1000 directories, measured Go/Rust time
  ratios range from 1.27x to 9.30x for those workloads.
- [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729)
  passes sixteen Go/Rust stages, real fires, upgrades, moved executable, refusal
  and preservation of personal entries.
- Dashboard acceptance retains 34 comparable screenshot pairs, independent blind
  review, responsive geometry and real CRUD interactions. Subsequent native
  qualification preserves those assets and passes the complete HTTP comparison.

These runs qualify their recorded source and inputs. Documentation-only
reconciliation does not change the accepted runtime or fixture closure.

The conversion was a one-time transaction. Its qualification workflow, controllers
and converter patch are retired: the converter refuses an app already marked as
lifted, and no original fallback remains to measure. Git history retains them.

## Compatibility boundaries

Accepted differences are documented in [DECISIONS](DECISIONS.md). Authorization
JSON/timestamp library semantics do not apply to configuration or history.
Direct-description timezone-library behavior does not waive history formatting.
Preserve licensed source-derived implementations and narrow exact exceptions.
Windows has no built-in cron daemon or `crontab`; process compatibility tests do
not establish system scheduling without those external tools.

## Migration execution record

Private tracker records and `.state/` retain source adoption hashes, task
ownership, storage receipts and integration evidence. The migration's local
execution restriction prohibits project Go/Rust/Bun builds, tests, dependency
fetches and executable downloads; qualification uses hosted runners. Its
aggregate ceiling is 5,000,000,000 allocated bytes across `rust/`, `.state/`,
`.tmp/` and `.cache/`, deduplicated by inode. Normal incrementals and other
workers' files remain preserved. These limits describe this migration session,
not normal contributor prerequisites.
