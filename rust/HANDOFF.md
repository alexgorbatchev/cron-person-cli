---
created_on: 2026-11-25 07:38
last_modified: 2026-11-29 15:48
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill. The private tracker owns claims and execution identity; source records do not transfer ownership.

The complete rewrite remains authorized and unfinished. Default builds, installed application and `main` remain Go. Do not cut over, publish a tagged release or change the installed development override before the accepted checks pass. The published candidate branch is `fix/4613-native-platform-parity` at `eb3e62a50f85a73c023cb18988758c6e73eafb5f`.

## Executed evidence

- Linux assembled replay at `0d1865d`: actual Go 556/556; Rust 538 exact plus 18 exact approved differences, zero unexpected differences and zero recorded-case fallbacks. Ordinary tests retain the custom-TZif history regression. Current notices are regenerated in `eb3e62a` but require hosted execution.
- Native dashboard: 337/337 fresh Go/Rust HTTP comparisons pass. Fresh actual Go/Rust browser and terminal captures at `0d1865d` have 34/34 byte-identical PNGs, four matching help texts and 26 matching browser geometries without horizontal overflow. CRUD filesystem assertions and independent blind screenshot review pass. Both servers, browser and owned fixtures are cleaned up.
- [Six-host release qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46317517282) at `fd7439c` passes all six native build/execution jobs and existing Go verification of twelve archive aliases. Native ARM64 Linux output is musl/static. This does not qualify the unfinished Rust published-release verifier or change release defaults.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181) at `0d1865d` passes all 15 actual CLI workloads at 10/100/1000 directories, five paired samples plus warmup, with zero fallback. At 1000 directories task-list medians are Go 484.54ms/Rust 54.18ms; these are workload measurements, not a universal speed claim.
- [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729) at `0d1865d` passes all 16 Go/Rust stages, including five real minute boundaries per implementation, upgrades, moved executable, changed/revoked refusal and preserved personal entries. Owned containers are removed.
- [Library native R9](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46322849148) at `eb3e62a` passes all four Linux/macOS hosts. Both Windows hosts pass default/plain tests, including three mandatory Store mode regressions; all 93 Store cases pass with only the existing sixteen approved differences. Ten system-crontab process differences remain. Strict Clippy rejects the Windows-only cleanup primitive under its Unix read-only lint; a narrow expectation is prepared without changing its behavior.

## Active qualification and remaining work

[Application native R1](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46322848848) at exact `eb3e62a` passes both Linux build/strict-Clippy phases, every other ordinary integration target and all fresh Go help/parser/completion matrices; its enabled custom-TZif history regression fails. macOS and Windows stop before compilation on an assertion comparing a temporary path's spelling with its resolved form. The one-line assertion correction is prepared. The application controller keeps each target's failures, requires positive portable history execution and an exact Windows job-cleanup test pass.

Windows history still falls back inside its implementation. Removing the guard while retaining the current UTC stub would change local-time behavior. Unix custom-TZif acceptance also differs from Go. The existing history-timezone decision must resolve this boundary; direct cron-description timezone approval does not cover run-history formatting. The enabled failing regression remains authoritative.

Windows system-crontab production changes remain held for the existing source-size decision. Three genuine Windows console cancellation/shutdown tests are prepared using isolated consoles, checked nonzero process groups and bounded job cleanup; each must pass explicitly in hosted execution. Whole-application first-party coverage is being prepared using the existing LLVM infrastructure; earlier library/slice coverage does not establish complete assembled-source coverage.

The managed-reference migration-tool implementation remains inactive pending its native-SDK provenance decision and final gates. Dashboard's current real HTTP replay passes independently; the stale generated SDK recording remains a separate gate blocker. Reconcile managed provenance, generated dispatch/dependency registrations and `PORT_MAP.md` before zero-fallback lift. Preserve original recordings, exact approved differences and kill switches until lift succeeds.

The standalone Rust published-release verifier is under source preparation with genuine Go adapter recordings. Decoder compatibility and unstable multiple-error order have separate pending decisions; do not assume approval. Default recipe/release migration, pure Rust lift, repeated pure replay and final native acceptance remain required.

## Resources and continuation

The hard aggregate limit is 5,000,000,000 allocated bytes across `rust/`, `.state/`, `.tmp/` and `.cache/`, deduplicated by inode. No local Rust build, tests, Clippy, coverage or dependency fetch is authorized. Source formatting and offline metadata are allowed. Use hosted qualification for execution, preserve normal incremental caches, and retain private ownership/evidence receipts under `.state/`.

Use `uv run --no-project python` for native harnesses. The parent validation guard permits serial Go checks under the unchanged hard limit; do not run concurrent local builds. Parent claims remain owned; do not reclaim a task because a status is old. Durable current claims, exact source manifests, cleanup receipts and decision-page subscriptions are recorded privately.

Next: publish the prepared path/lint corrections and Windows console tests, rerun both native matrices, finish separately owned verifier/coverage source and required decisions, then complete all acceptance before lift and default integration. Resume existing receipts instead of repeating completed capacity, daemon or UI delivery.
