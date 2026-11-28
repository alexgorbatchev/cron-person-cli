---
created_on: 2026-11-25 07:38
last_modified: 2026-11-28 08:50
status: current
---

# Rust migration map

Goal: a standalone Rust cron-person preserving the CLI, persisted state, platform contracts and embedded CRUD dashboard. [Accepted decisions](DECISIONS.md), [validation plan](research/migration-plan.md), [domain terms](GLOSSARY.md), [resume point](HANDOFF.md).

| Order | Unit | State | Evidence / coverage ledger |
| --- | --- | --- | --- |
| 0 | Full CLI/HTTP baseline | recorded | [Ledger](units/application-baseline.md): 556/556 original CLI and 337/337 HTTP; 34 inspected pre-change screenshots |
| 1 | Rust front door | native generation published as 687ba4e | 556/556 CLI with 553 Go fallbacks; kill switch passes with all fallbacks; 337/337 HTTP through Go |
| 2 | display | library published as 8bb6179 | [Ledger](units/display.md): genuine gate and 1,975 exact comparisons; application/native-platform acceptance pending |
| 3 | cronrc | library integrated as 3141923; loader decision pending | [Ledger](units/cronrc.md): all 12 gates and 830 cases; original 777-case prefix and sole approved panic-to-error difference retained; named-IANA/custom-ZONEINFO behavior incomplete |
| 3 | filelock | library published as db231f9 | [Ledger](units/filelock.md): all 12 gates, 62 exact comparisons, 116 Linux process assertions; application/native-platform acceptance pending |
| 3 | config | library integrated as c9aac39 | [Ledger](units/config.md): all 12 gates, 892 exact comparisons, 98.78% lines / 98.08% functions; 533/536 source lines; application/native-platform acceptance pending |
| 4 | history | library integrated as dc74ed3, repaired in 82ed2d4 | [Ledger](units/history.md): all 12 gates, 3,971 exact comparisons, 305 Linux process assertions, 94.79% lines; application/native-platform acceptance pending |
| 4 | store | library integrated as 964110e | [Ledger](units/store.md): all 12 gates, 93 cases with 16 approved authorization-data differences, 160 Linux assertions; application/native-platform acceptance pending |
| 5 | crontab | independent operations published as 51c009f | [Ledger](units/crontab.md): all 12 gates and 1,793 exact comparisons; generation/store sync, Windows commands and application acceptance open |
| 5 | hook | generation published as 687ba4e; export worker active | [Ledger](units/hook.md): all 12 generation gates and 468 exact comparisons; native generation CLI/process/visual checks pass; separate export library and app integration in progress |
| 5 | runner | implementation worker active | Genuine replay accepts 315/315 cases with three approved authorization-JSON differences; native lifecycle, fresh provenance, coverage and final gate in progress |
| 6 | CLI/dashboard | open | Complete command/help/attachment and HTTP/static/security contracts |
| 7 | Build/release helpers | isolated bootstrap published as d4515f3 | [Ledger](units/bootstrap.md): all 12 Linux gates and 169 observations; fake tools preserve installed state; three terminal pairs pass blind review; platform/recipe integration open |
| 7 | Native six-platform CI | published as 9edd8d7; repair worker owns failures | [Runbook](research/native-ci.md), [first run](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46164789831): all six hosts executed and failed; process/locking/fixture repairs in progress |
| 8 | Lift/default build | open | All unit gates, complete replay, zero fallbacks, native platforms, coverage, UI, capacity and daemon evidence required |

No complete application unit is accepted on all six platforms. Unit ledgers inventory source APIs, side effects, adapters, observations, native tests and unresolved gaps. A passing generated gate alone never closes a source unit. Generate `PORT_MAP.md` with `rust-anything map --write` at checkpoints and reconcile its measured state with this plan.

Reviewed original-source accounting is active with the unchanged three-times-plus-fifty limit. Configuration/history retain exact data behavior; only authorization serialization has the accepted library-semantics exception. Linux library gates do not establish application wiring or native-platform acceptance.

Approval through validated completion and accepted cron/source-accounting/CI/authorization decisions are in ADR-005 and ADR-007 through ADR-011. The separate named-timezone loader decision remains open. Tagged releases, installed development override changes, a frontend rewrite and an in-process scheduler remain outside scope.
