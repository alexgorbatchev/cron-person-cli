---
created_on: 2026-11-25 07:38
last_modified: 2026-11-29 15:55
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill. The private tracker owns claims and execution identity; source records do not transfer ownership.

The complete rewrite remains authorized and unfinished. Default builds, installed application and `main` remain Go. Do not cut over, publish a tagged release or change the installed development override before the accepted checks pass. The published candidate branch is `fix/4613-native-platform-parity` at `f3d27ad5f10431e4ea7210fa85708b7fd276208d`.

## Executed evidence

- Linux assembled replay at `0d1865d`, repeated by independent coverage R1 at `a239bec`: actual Go 556/556; Rust 538 exact plus 18 exact approved differences, zero unexpected differences and zero recorded-case fallbacks. Ordinary tests retain the custom-TZif history regression. Current notices pass the hosted freshness check.
- Native dashboard: 337/337 fresh Go/Rust HTTP comparisons pass. Fresh actual Go/Rust browser and terminal captures at `0d1865d` have 34/34 byte-identical PNGs, four matching help texts and 26 matching browser geometries without horizontal overflow. CRUD filesystem assertions and independent blind screenshot review pass. Both servers, browser and owned fixtures are cleaned up.
- [Six-host release qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46317517282) at `fd7439c` passes all six native build/execution jobs and existing Go verification of twelve archive aliases. Native ARM64 Linux output is musl/static. This does not qualify the unfinished Rust published-release verifier or change release defaults.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181) at `0d1865d` passes all 15 actual CLI workloads at 10/100/1000 directories, five paired samples plus warmup, with zero fallback. At 1000 directories task-list medians are Go 484.54ms/Rust 54.18ms; these are workload measurements, not a universal speed claim.
- [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729) at `0d1865d` passes all 16 Go/Rust stages, including five real minute boundaries per implementation, upgrades, moved executable, changed/revoked refusal and preserved personal entries. Owned containers are removed.
- [Library native R10](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46323898906) at `8c24a1f` passes both Linux hosts and macOS ARM64. macOS x64 fails a runner test that reads a published PID file before its contents exist. Both Windows hosts pass default/plain tests and strict Clippy; ten system-crontab process differences remain. Earlier R9 proves all 93 Store observations with only the existing sixteen approved differences.

## Active qualification and remaining work

[Application native R2](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46323897019) at `8c24a1f` reaches actual compilation and tests on all six hosts and fails all six jobs. Besides the known timezone/Windows-history gaps, retained reports expose Darwin PTY pointer types and physical-path fixture assumptions, Windows reference executable naming and diagnostic assertions, and genuine Windows directory-open/history-pruning error differences. The nine-path repair in `f3d27ad` preserves exact paired comparisons and cleanup assertions. [Application R3](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46325811995) and [library R11](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46325822836) run that exact revision; retain every remaining failure.

[Independent application coverage R1](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46324738578) at `a239bec` executes the full unfiltered suite, fresh Go matrices, all 556 CLI and 337 HTTP observations, and a real stdin/environment/persisted-history consumer. CLI/HTTP observations match with zero fallback, but the controller rejects the HTTP report's zero-fallback object and duplicate compiler path aliases in LLVM output. These accounting defects require repair and a fresh run. The enabled timezone test also fails. Full raw mappings remain retained; there is no accepted assembled line/function coverage percentage.

Windows history still falls back inside its implementation. Removing the guard while retaining the current UTC stub would change local-time behavior. Unix custom-TZif acceptance also differs from Go. The existing history-timezone decision must resolve this boundary; direct cron-description timezone approval does not cover run-history formatting. The enabled failing regression remains authoritative.

Windows system-crontab production changes remain held for the existing source-size decision. Three genuine Windows console cancellation/shutdown tests execute with isolated consoles, checked nonzero process groups and bounded job cleanup. Actual R2 failures prompted reference naming and source-faithful exit-diagnostic repairs; each test must explicitly pass in hosted execution. Earlier library/slice coverage does not establish complete assembled-source coverage.

The managed-reference migration-tool implementation remains inactive pending its native-SDK provenance decision and final gates. Dashboard's current real HTTP replay passes independently; the stale generated SDK recording remains a separate gate blocker. Source audit establishes that the installed lift generator flattens nested task routes and omits native dependencies/default-feature settings. Resolve the submitted dispatcher-extension decision before invoking wire/lift; reconcile managed provenance, registrations and `PORT_MAP.md`. Preserve original recordings, exact approved differences and kill switches until lift succeeds.

The standalone Rust published-release verifier has genuine Go adapter recordings and an inactive source candidate. Its separate hosted compile/replay lane and bounded transport cleanup are under preparation; independent review requires same-host redirect authorization and Windows error-casing corrections. Decoder compatibility and unstable multiple-error order have separate pending decisions; do not assume approval. Default recipe/release migration, pure Rust lift, repeated pure replay and final native acceptance remain required.

## Resources and continuation

The hard aggregate limit is 5,000,000,000 allocated bytes across `rust/`, `.state/`, `.tmp/` and `.cache/`, deduplicated by inode. No local Rust build, tests, Clippy, coverage or dependency fetch is authorized. Source formatting and offline metadata are allowed. Use hosted qualification for execution, preserve normal incremental caches, and retain private ownership/evidence receipts under `.state/`.

Use `uv run --no-project python` for native harnesses. The parent validation guard permits serial Go checks under the unchanged hard limit; do not run concurrent local builds. Parent claims remain owned; do not reclaim a task because a status is old. Durable current claims, exact source manifests, cleanup receipts and decision-page subscriptions are recorded privately.

Next: inspect the actual R3/R11 outcomes, finish and qualify the separately owned verifier/coverage repairs and required decisions, then complete all acceptance before lift and default integration. Resume existing receipts instead of repeating completed capacity, daemon or UI delivery.
