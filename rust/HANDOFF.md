---
created_on: 2026-11-25 07:38
last_modified: 2026-11-28 08:50
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill before continuing. The private tracker owns claims and execution identity; source records do not transfer ownership.

The rewrite remains approved through validated completion. Default builds remain Go. The [application baseline](units/application-baseline.md) has 556 CLI and 337 HTTP cases. Native shell generation handles three CLI cases; 553 CLI cases and all HTTP cases still fall back to Go. This is not an application completion checkpoint.

Run the complete CLI fixture around the Rust executable:

```sh
rust-anything app replay . --build 'bun rust/reference/cli-rust-run.mjs rust/app/target/debug/cron-person' --json
```

The fixture owns setup, raw output normalization and cleanup independently of fallback selection. Do not use the earlier direct-Rust replay command without it. Keep the original recordings and kill switches until zero-fallback lift acceptance.

Published foundations include display (`8bb6179`), filelock (`db231f9`, launcher `874a302`), hook generation/application wiring (`687ba4e`), independent crontab operations (`51c009f`) and isolated development bootstrap (`d4515f3`). The native six-platform workflow is published as `9edd8d7`. Its [first actual run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46164789831) fails on all six hosts. A separate worker owns repairs in an isolated checkout; do not overwrite its files or infer native acceptance from local compilation.

The reviewed [source-accounting tool](tooling/README.md) is integrated as `ec4ec07`, retaining the unchanged three-times-plus-fifty limit and genuine recording provenance. Configuration (`c9aac39`) passes all 12 gates at 533/536 lines and 892 exact observations. History (`dc74ed3`, rename repair `82ed2d4`) passes all 12 gates with 3,971 exact observations and 305 Linux process assertions. Store (`964110e`) passes all 12 gates with 93 observations, including 16 exact authorization-data differences permitted by ADR-011, and 160 Linux native assertions. Application/native-platform integration remains open; see the [unit ledgers](MAP.md).

Cronrc (`3141923`) passes all 12 gates and 830 observations, preserving the original 777-case prefix and the sole approved month-question-mark panic-to-error difference. Portable UTC, Local, empty and invalid-name prefix diagnostics match. Named-IANA and custom-ZONEINFO validity/error precedence remain unfinished and await the existing loader decision. The passing corpus does not cover that unresolved behavior.

The parent owns shared maps and application integration. Separate workers own runner implementation, native hook-export library characterization and six-platform repairs. Runner replay currently accepts 315/315 cases, including three exact authorization-JSON differences; fresh provenance, coverage and its final gate remain worker-owned. Continue independent application work while the loader decision and native repairs are pending. Never poll delegated tasks before their completion notification or reclaim a stale-looking claim.

Actual pre-change dashboard/help captures are retained under `.state/rust-ui-baseline/`; hook generation before/after captures are under `.state/rust-hook-ui/`. Final application captures and blind review, complete native execution, capacity/daemon checks, build/release recipe migration and zero-fallback lift remain required. Run native Python harnesses through `uv run --no-project python` at the repository root; preserve the shared `.venv` and normal incremental caches. Retain private logs, ownership receipts and cleanup evidence under `.state/`; Omnigraph is available through Executor for durable verified decisions and lessons.
