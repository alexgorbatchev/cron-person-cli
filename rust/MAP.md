---
created_on: 2026-11-25 07:38
last_modified: 2026-11-29 08:00
status: current
---

# Rust migration map

Goal: a standalone Rust cron-person preserving the CLI, persisted state, platform contracts and embedded CRUD dashboard. [Accepted decisions](DECISIONS.md), [validation plan](research/migration-plan.md), [domain terms](GLOSSARY.md), [resume point](HANDOFF.md).

| Order | Unit | State | Evidence / coverage ledger |
| --- | --- | --- | --- |
| 0 | Full CLI/HTTP baseline | recorded | [Ledger](units/application-baseline.md): 556/556 original CLI and 337/337 HTTP; 34 inspected pre-change screenshots |
| 1 | Rust front door | native hook, directory, system status, task listing and crontab | [Application ledger](units/application-baseline.md): 540 exact CLI cases plus 16 exact approved JSON diagnostics; 369 Go fallbacks; 32 process tests, strict Clippy, 95.98% line / 91.46% function coverage and blind-reviewed captures pass; dashboard application wiring remains open |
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
| 6 | CLI/dashboard | native dashboard unit in progress | Complete command/help/attachment and HTTP/static/security contracts; existing React bundle retained |
| 7 | Build/release helpers | isolated bootstrap published as d4515f3; six-host repairs in c3b1ee8 | [Ledger](units/bootstrap.md): all 12 Linux gates and 169 observations; six-host process tests pass; fake tools preserve installed state; three terminal pairs pass blind review; recipe integration open |
| 7 | Native six-platform CI | five foundation libraries pass on all six hosts at c3b1ee8 | [Runbook](research/native-ci.md), [native run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46175452878): 69,634 fresh comparisons, zero differences; default/plain tests, strict Clippy and compilation pass on every host; application qualification remains open |
| 8 | Lift/default build | open | All unit gates, complete replay, zero fallbacks, native platforms, coverage, UI, capacity and daemon evidence required |

No complete application unit is accepted on all six platforms. Unit ledgers inventory source APIs, side effects, adapters, observations, native tests and unresolved gaps. A passing generated gate alone never closes a source unit. Generate `PORT_MAP.md` with `rust-anything map --write` at checkpoints and reconcile its measured state with this plan.

Reviewed original-source accounting is active with the unchanged three-times-plus-fifty limit. Configuration/history retain exact data behavior. Authorization serialization and direct-description timezone lookup have explicit library-semantics exceptions. The approved managed executable/provenance extension is in progress; dashboard activation awaits its qualification. Linux library gates do not establish application wiring or native-platform acceptance.

Approval through validated completion and accepted cron/source-accounting/CI/authorization/timezone/provenance decisions are in ADR-005 and ADR-007 through ADR-013. Tagged releases, installed development override changes, a frontend rewrite and an in-process scheduler remain outside scope.
