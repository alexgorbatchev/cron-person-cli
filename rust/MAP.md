---
created_on: 2026-11-25 07:38
last_modified: 2026-12-26 20:25
status: current
---

# Rust migration map

The standalone Rust application preserves the CLI, persisted state, platform
contracts and embedded CRUD dashboard. Development, CI and release commands use
the native application. The original Go source remains an independent oracle.
See [accepted decisions](DECISIONS.md), [validation plan](research/migration-plan.md),
[domain terms](GLOSSARY.md) and [integration reference](HANDOFF.md).

## Application acceptance

[Final qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46646979549)
passes native Linux, macOS and Windows on x64 and ARM64. Each host builds and
starts with Go and Bun absent, runs native tests and strict Clippy. Linux/macOS
execute the persistent CLI corpus; Windows executes portable contracts.
Application replay accepts 538 exact cases and eighteen narrowly approved
differences out of 556; HTTP matches 337/337. First-party application coverage is
94.84% of lines and 91.69% of functions; dashboard coverage is 94.94% and 90.77%.
All twelve library coverage gates and the original Go race/per-package checks pass.

The [actual project lift](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46629640670)
passes converter tests, strict Clippy and the project transaction. The adopted,
hash-verified source removes generated Go bridges and the original-runtime
dispatcher. Direct native fixture calls preserve the original test inputs and
assertions; the final qualification above exercises the adopted source.

The conversion was a one-time transaction. Its qualification workflow, controllers
and converter patch are retired: the converter refuses an app already marked as
lifted, and no original fallback remains to measure. Git history retains them.

## Unit evidence

The ledgers retain the genuine migration gates and source inventories at their
recorded revisions. Final native acceptance and coverage are supplied by the
application qualification above; historical bridge benchmarks describe fixture
boundaries rather than whole-application performance.

| Unit | Migration observations | Evidence |
| --- | --- | --- |
| Baseline | 556 CLI and 337 HTTP cases; comparable UI and terminal captures | [Application baseline](units/application-baseline.md) |
| display | 1,975 exact comparisons; all twelve gates | [Ledger](units/display.md) |
| cronrc | 878 cases, thirteen exact approved differences; original prefixes retained | [Ledger](units/cronrc.md) |
| filelock | 62 exact comparisons, native contention and all twelve gates | [Ledger](units/filelock.md) |
| config | 892 exact comparisons; all twelve gates and unchanged size limit | [Ledger](units/config.md) |
| history | 3,971 exact comparisons; native lifecycle and source-derived timezone handling | [Ledger](units/history.md) |
| store | 93 cases, sixteen approved authorization-data differences; raw path diagnostics | [Ledger](units/store.md) |
| crontab | 1,793 comparisons; native Unix/Windows processes and accepted source accounting | [Ledger](units/crontab.md) |
| crontab store integration | 234 exact observations; native sync/uninstall and process fixtures | [Ledger](units/crontab-sync.md) |
| hook generation | 468 exact comparisons; all twelve gates | [Ledger](units/hook.md) |
| hook export | 104 cases, one approved JSON difference; native integration | [Ledger](units/hook-export.md) |
| runner | 318 cases, three approved authorization-data differences; cancellation and descendant cleanup | [Ledger](units/runner.md) |
| history CLI | Native history, output, live follow and local timezone comparisons | [Ledger](units/history-cli.md) |
| dashboard | Embedded existing React/shadcn bundle; real CRUD and independent visual review | [Ledger](units/dashboard.md) |
| development bootstrap | Native build/install helper and original behavior comparisons | [Ledger](units/bootstrap.md) |

## Delivery and tooling acceptance

- [Native release qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46646956629)
  passes stripped/LTO build, actual startup, notices and packaging on all six
  hosts. Both production verifiers accept twelve archive aliases and checksums.
  Default release recipes and the publication workflow use this native path.
- [Security qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46647578938)
  passes Rust advisories, three-platform Go vulnerability analysis, workflow
  checks and the pinned distributed-skill validator.
- [Standalone verifier](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46548140616)
  passes six native hosts. [SDK qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46587721759)
  passes 581 exact comparisons, genuine gate, shadow and benchmark. Its measured
  fixture boundary is slower than Go.
- [Managed migration reference](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46564196946)
  passes Linux pure-Go provenance and dashboard qualification. Ordinary cgo
  controls remain independent; managed cgo builds are explicitly rejected.
  Installed migration tooling remains unchanged.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46620507395)
  passes fifteen paired workloads at 10/100/1000 directories with zero fallback.
  [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729)
  passes sixteen stages including real fires, upgrades, moved binaries, refusals
  and personal-entry preservation.
- UI evidence retains 34 comparable screenshot pairs, independent blind review,
  responsive geometry and real interactions. Native HTTP replay verifies the
  preserved assets and server behavior.

The generated `PORT_MAP.md` retains historical glue registrations; it is not a
runtime dependency inventory. Source adoption and final acceptance above define
the native delivery state.

Reviewed original-source accounting uses the unchanged three-times-plus-fifty
limit. Configuration and history preserve their data contracts. Authorization
serialization and direct-description timezone lookup have explicit exceptions.
ADR-005 and ADR-007 through ADR-013 record approved scope and behavior;
ADR-014/015 record technical choices without new behavior waivers. Tagged
releases, installed development override changes, a frontend rewrite and an
in-process scheduler remain outside this migration's scope.
