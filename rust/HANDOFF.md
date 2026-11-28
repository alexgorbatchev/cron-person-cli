---
created_on: 2026-11-25 07:38
last_modified: 2026-11-28 10:58
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill before continuing. The private tracker owns claims and execution identity; source records do not transfer ownership.

The rewrite remains approved through validated completion. Default builds remain Go. The [application baseline](units/application-baseline.md) has 556 CLI and 337 HTTP cases. Native hook, directory, system status and task-list operations handle 138 CLI cases; 418 CLI cases and all HTTP cases still fall back to Go. Inspection integration passes full replay, 23 application process tests, strict Clippy, 95.79% line / 93.85% function coverage and seven blind-reviewed terminal pairs. The approved month-question-mark description case returns an error instead of panicking. This is not an application completion checkpoint.

Run the complete CLI fixture around the Rust executable:

```sh
bun rust/reference/cli-acceptance.mjs --build 'bun rust/reference/cli-rust-run.mjs rust/app/target/debug/cron-person'
```

The fixture owns setup, raw output normalization and cleanup independently of fallback selection. The acceptance command runs the genuine comparator and accepts only 12 exact authorization-JSON diagnostic differences under ADR-011, retaining its raw failure report and unchanged originals. Do not use the earlier direct-Rust replay command without the fixture. Keep original recordings and kill switches until zero-fallback lift acceptance; the tool's lift command still needs support for these approved application differences.

Published foundations include display (`8bb6179`), filelock (`db231f9`, launcher `874a302`), hook generation/application wiring (`687ba4e`), independent crontab operations (`51c009f`) and isolated development bootstrap (`d4515f3`). Native process/locking repairs are published as `c3b1ee8`; all 36 Linux migration checks and 2,024 fresh Go/Rust observations pass, with first-party line/function coverage above 90% for all three repaired libraries. Integrated root Go tests, vet and the unchanged per-package race-coverage checker pass. The [six-host native rerun](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46175452878) passes on that exact SHA with 69,634 fresh comparisons and zero mismatches. Every host passes default/plain tests, strict Clippy, native process contracts and compilation. Actual step timings and platform limits are recorded in the [runbook](research/native-ci.md). Windows crontab remains text-only; this five-library qualification does not establish complete application acceptance. Preserve the isolated repair checkout until retained evidence and consumers are reconciled.

The reviewed [source-accounting tool](tooling/README.md) is integrated as `ec4ec07`, retaining the unchanged three-times-plus-fifty limit and genuine recording provenance. Configuration (`c9aac39`) passes all 12 gates at 533/536 lines and 892 exact observations. History (`dc74ed3`, rename repair `82ed2d4`) passes all 12 gates with 3,971 exact observations and 305 Linux process assertions. Store (`964110e`) passes all 12 gates with 93 observations, including 16 exact authorization-data differences permitted by ADR-011, and 160 Linux native assertions. Application/native-platform integration remains open; see the [unit ledgers](MAP.md).

Cronrc (`3141923`) passes all 12 gates and 830 observations, preserving the original 777-case prefix and the sole approved month-question-mark panic-to-error difference. Portable UTC, Local, empty and invalid-name prefix diagnostics match. Named-IANA and custom-ZONEINFO validity/error precedence remain unfinished and await the existing loader decision. The passing corpus does not cover that unresolved behavior.

The parent owns shared maps and application integration. A separate crontab-sync worker owns the store-dependent generation, preview, serialized update and uninstall library, genuine adapters and its ledger; parent wiring follows qualification. The runner library is published as `aaba87f`: all twelve gates pass, all 318 recorded observations pass with exactly three approved authorization-data differences, and the mixed Go/Rust lifecycle harness passes 131 assertions. First-party Rust coverage is 91.35% lines and 90.11% functions. The original Go cancellation repair is published as `90a4b33`; scheduled group escalation now completes even when the shell leader exits early. Normal root Go tests, vet and coverage pass against that source checkpoint. Native application wiring and release-host execution remain open.

Native hook export is published as `0e77f7a`: all 12 gates pass, 104 recorded observations pass with one exact approved authorization-data difference, and first-party coverage reaches 96.60% lines / 95.45% functions. Its filesystem bridge benchmark is slower at 0.7796 times Go performance. Dependency repair `7c1a5a8` preserves raw filename bytes through Store and Cronrc errors; both genuine gates and their first-party coverage pass. Application export wiring passes 11 real process tests, strict Clippy and 94.01% line / 100% function coverage. Full CLI replay has 554 exact cases and the two approved diagnostics; both kill switches restore 556 exact cases. Five terminal pairs pass blind review. HTTP remains 337/337 through Go.

Completed-output cleanup restored capacity for bounded validation under the unchanged 5 GB task allowance. The proposed larger allowance remains unanswered. Preserve active incremental state and shared dependencies, measure attributable growth before further builds, and remove only verified completed owned outputs. The named-timezone loader decision independently suspends only dependent cron work.

Actual pre-change dashboard/help captures are retained under `.state/rust-ui-baseline/`; hook generation before/after captures are under `.state/rust-hook-ui/`. Final application captures and blind review, complete native execution, capacity/daemon checks, build/release recipe migration and zero-fallback lift remain required. Run native Python harnesses through `uv run --no-project python` at the repository root; preserve the shared `.venv` and normal incremental caches. Retain private logs, ownership receipts and cleanup evidence under `.state/`; Omnigraph is available through Executor for durable verified decisions and lessons.
