---
created_on: 2026-11-25 07:38
last_modified: 2026-11-29 15:48
status: current
---

# Rust migration map

Goal: a standalone Rust cron-person preserving the CLI, persisted state, platform contracts and embedded CRUD dashboard. [Accepted decisions](DECISIONS.md), [validation plan](research/migration-plan.md), [domain terms](GLOSSARY.md), [resume point](HANDOFF.md).

| Order | Unit | State | Evidence / coverage ledger |
| --- | --- | --- | --- |
| 0 | Full CLI/HTTP baseline | recorded; current frontend recaptured | [Ledger](units/application-baseline.md): 556 original CLI and 337 HTTP cases. Fresh Go/Rust dashboard CRUD, 34 matching screenshots, four matching help texts and blind review pass at `0d1865d`. |
| 1 | Rust front door | assembled; cross-platform acceptance incomplete | [Application run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181) at `0d1865d`: fresh Go 556/556; Rust 538 exact plus 18 exact approved differences, zero unexpected differences and zero CLI-case fallbacks. Custom-TZif history remains a failing regression; Windows history still falls back. |
| 2 | display | library published as 8bb6179; six-host native checks pass | [Ledger](units/display.md): genuine gate and 1,975 exact comparisons; full application acceptance pending |
| 3 | cronrc | library integrated; approved timezone-library behavior validated on Linux | [Ledger](units/cronrc.md): 12/12 gates, 878 cases with thirteen exact approved differences; original 777/830 prefixes retained; 138 native loader observations, 16 tests and 96.02% line / 94.74% function coverage |
| 3 | filelock | library published as db231f9; six-host repairs in c3b1ee8 | [Ledger](units/filelock.md): all 12 gates, 62 exact comparisons; native contention checks pass on all six hosts; full application acceptance pending |
| 3 | config | library integrated as c9aac39; shared diagnostics as 4c5f4b6 | [Ledger](units/config.md): all 12 gates, 892 exact comparisons, 98.80% lines / 98.11% functions; 536/536 source lines; native-platform acceptance pending |
| 4 | history | library integrated as dc74ed3, repaired in 82ed2d4 | [Ledger](units/history.md): all 12 gates, 3,971 exact comparisons, 305 Linux process assertions, 94.79% lines; application/native-platform acceptance pending |
| 4 | store | library integrated as 964110e; raw diagnostics repaired in 7c1a5a8 | [Ledger](units/store.md): all 12 gates, 93 cases with 16 approved authorization-data differences, 160 Linux assertions; raw path bytes survive Store and Cronrc contexts; native hook-export integration passes |
| 5 | crontab | independent operations published as 51c009f; native CLI integrated | [Ledger](units/crontab.md): all 12 gates and 1,793 exact comparisons; CLI retains typed child exit status; Windows commands and other-host application acceptance open |
| 5 | crontab store integration | published as 0ee4284; native Unix CLI integrated | [Library ledger](units/crontab-sync.md), [application ledger](units/application-baseline.md): 12/12 gates, 234 exact observations, 215 native assertions; nine CLI process tests and six blind-reviewed terminal pairs; other native hosts remain open |
| 5 | hook | generation published as 687ba4e; export library as 0e77f7a | [Generation](units/hook.md) passes all 12 gates and 468 exact comparisons. [Export](units/hook-export.md) passes all 12 gates, 104 cases with one approved JSON difference and 96.60% line coverage; native CLI/process/visual checks pass |
| 5 | runner | library integrated as aaba87f | [Ledger](units/runner.md): all 12 gates, 318 cases with three approved authorization-data differences, 131 Linux lifecycle assertions, 91.35% lines / 90.11% functions; application/native-platform acceptance pending |
| 6 | CLI/dashboard | native application wiring published; acceptance incomplete | Existing React/shadcn bundle is embedded. Current Linux HTTP replay passes 337/337 fresh comparisons; actual CRUD and blind-reviewed UI pass. Full CLI coverage, Windows console behavior, history timezone compatibility and six-host application acceptance remain open. |
| 7 | Build/release helpers | native build/archive candidates qualified; default integration open | [Release run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46317517282) at `fd7439c`: all six native hosts and mandatory existing Go verification of twelve archive aliases pass. Isolated [bootstrap](units/bootstrap.md) is gated. Standalone Rust published-release verifier and default recipe migration remain open. |
| 7 | Native six-platform CI | extended libraries and assembled application under qualification | [Runbook](research/native-ci.md). [Library R9](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46322849148) passes all four Linux/macOS jobs and Windows Store observations/default/plain tests; Windows crontab differences and a test-helper lint remain. [Application R1](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46322848848) passes other Linux integration targets and fresh matrices but retains the timezone regression. macOS/Windows stop at a temporary-path controller assertion; correction prepared. |
| 7 | Capacity and real cron | paired Linux acceptance passes at `0d1865d` | [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181): all 15 workloads at 10/100/1000 directories pass with zero fallback. [Debian daemon](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729): all 16 stages pass, including five real minute boundaries per implementation, upgrades, moved binary, refusal and preserved personal entries. |
| 8 | Lift/default build | open | All unit gates, complete replay, zero fallbacks, native platforms, coverage, UI, capacity and daemon evidence required |

No complete application unit is accepted on all six platforms. Unit ledgers inventory source APIs, side effects, adapters, observations, native tests and unresolved gaps. A passing generated gate alone never closes a source unit. Generate `PORT_MAP.md` with `rust-anything map --write` at checkpoints and reconcile its measured state with this plan.

The generated port map still lists historical glue registrations. Reconcile those registrations and managed recording provenance before lift; do not infer current fallback counts from its stale glue summary. Actual assembled replay and native tests above are the current execution evidence.

Reviewed original-source accounting is active with the unchanged three-times-plus-fifty limit. Configuration/history retain exact data behavior. Authorization serialization and direct-description timezone lookup have explicit library-semantics exceptions. The approved managed executable/provenance extension is in progress; dashboard activation awaits its qualification. Linux library gates do not establish application wiring or native-platform acceptance.

Approval through validated completion and accepted cron/source-accounting/CI/authorization/timezone/provenance decisions are in ADR-005 and ADR-007 through ADR-013. Tagged releases, installed development override changes, a frontend rewrite and an in-process scheduler remain outside scope.
