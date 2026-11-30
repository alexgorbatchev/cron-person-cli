---
created_on: 2026-11-25 07:38
last_modified: 2026-11-30 10:47
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill. The private tracker owns claims and execution identity; source records do not transfer ownership.

The complete rewrite remains authorized and unfinished. Default builds, installed application and `main` remain Go. Do not cut over, publish a tagged release or change the installed development override before the accepted checks pass. Candidate source is published on `fix/4613-native-platform-parity`; execution receipts below qualify only their stated revisions.

## Executed evidence

- Linux assembled replay at `0d1865d`, repeated by independent coverage R1 at `a239bec`: actual Go 556/556; Rust 538 exact plus 18 exact approved differences, zero unexpected differences and zero recorded-case fallbacks. Ordinary tests retain the custom-TZif history regression. Current notices pass the hosted freshness check.
- Native dashboard: 337/337 fresh Go/Rust HTTP comparisons pass. Fresh actual Go/Rust browser and terminal captures at `0d1865d` have 34/34 byte-identical PNGs, four matching help texts and 26 matching browser geometries without horizontal overflow. CRUD filesystem assertions and independent blind screenshot review pass. Both servers, browser and owned fixtures are cleaned up.
- [Six-host release qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46317517282) at `fd7439c` passes all six native build/execution jobs and existing Go verification of twelve archive aliases. Native ARM64 Linux output is musl/static. This does not qualify the unfinished Rust published-release verifier or change release defaults.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181) at `0d1865d` passes all 15 actual CLI workloads at 10/100/1000 directories, five paired samples plus warmup, with zero fallback. At 1000 directories task-list medians are Go 484.54ms/Rust 54.18ms; these are workload measurements, not a universal speed claim.
- [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729) at `0d1865d` passes all 16 Go/Rust stages, including five real minute boundaries per implementation, upgrades, moved executable, changed/revoked refusal and preserved personal entries. Owned containers are removed.
- [Library native R12](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46328731386) at `b596a18` passes both Linux and macOS hosts. Both Windows hosts fail only the ten held system-crontab process cases per feature mode. Windows history passes 3,971 original comparisons, 20 lifecycle checks and four root contracts. This does not establish native application history acceptance.
- [Application coverage R4](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46331114028) at `5b7f9f6` measures 3,192/3,381 production lines (94.41%) and 309/342 functions (90.35%). Independent audit reconstructs every source/count row and exact instantiation view across all 19 production files. Genuine CLI, HTTP and process consumers pass with zero fallback. The overall job remains failed because its full unfiltered suite retains the custom-TZif history regression.
- [Application native R5](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46331112108) at `5b7f9f6` passes every host's build, strict Clippy and locale tests. Four Unix hosts fail custom-TZif history; both Windows hosts fail history, native inspection and operational-parser checks. All three Windows Ctrl-Break cases and actual task-tree cleanup pass; both macOS hosts pass all 14 attachment cases.

## Active qualification and remaining work

The actual results above supersede older pending-run statements and repaired coverage-accounting failures. Preserve those historical failed reports. Coverage success remains distinct from passing the full application suite.

The history candidate preserves the original custom-TZif and local-time behavior through licensed source-derived timezone handling and routes Windows history/log/follow natively. The timezone source, pinned compiler/source identity, audited Linux coverage scope and five qualification integrations passed independent source review and 60 Python controller tests. Rust/Go compilation, actual timezone comparisons, six-host execution, final coverage and terminal acceptance remain outstanding. Direct-description timezone-library approval does not cover history formatting. Keep the enabled regression and exact comparisons; the source review grants no behavior exception. Build identity and supported flags are documented in [the history reference contract](reference/history-timezone/BUILD-IDENTITY.md).

Windows system-crontab production changes remain held until the implementation meets the unchanged three-times-plus-fifty size allowance and genuine gates. No increased allowance was approved. Simplify the implementation while preserving tests and source attribution, then execute both Windows hosts. Earlier library or slice coverage does not establish complete application acceptance.

The managed-reference runtime has reviewed signal/consumer/lease cleanup and bounded first-party coverage. Its exact packaged patch remains inactive pending hosted qualification. ADR-014 selects a pure-Go managed original only after complete comparison with an ordinary cgo-enabled control. The separate lane stages two fresh 140-case recordings without changing published originals, compares the unchanged 337-request HTTP corpus, and runs genuine bridge/gate/shadow/benchmark consumers. Managed cgo builds remain explicitly rejected; no native SDK provenance is claimed.

The installed lift generator flattens nested routes and omits dependency features. Preserve the custom dispatcher and actual dependency closure through an opt-in staged tool extension; this internal implementation choice is settled by ADR-015. Reconcile managed provenance, registrations and `PORT_MAP.md` before lift. Preserve original recordings, exact approved differences and kill switches until lift succeeds.

The [standalone verifier R3](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46331417100) builds and passes strict Clippy. Seventeen native tests pass; the raw-byte authorization contract fails before sending a request. Genuine replay retains 17 stable decoder differences and one unstable original error-order case among 256 inputs. Preserve stable behavior and raw header bytes through maintained parser/transport adaptation. Compare the complete error multiset only for that single demonstrated Go map-order case; every other byte/status comparison stays exact. These internal repairs are source work, not new waivers. Coverage, shadow/benchmark, six-host execution and all twelve actual archive checks remain required before replacing the Go verifier.

## Resources and continuation

The hard aggregate limit is 5,000,000,000 allocated bytes across `rust/`, `.state/`, `.tmp/` and `.cache/`, deduplicated by inode. No local Rust build, tests, Clippy, coverage or dependency fetch is authorized. Source formatting and offline metadata are allowed. Use hosted qualification for execution, preserve normal incremental caches, and retain private ownership/evidence receipts under `.state/`.

Use `uv run --no-project python` for native harnesses. The current allocation is above the local execution guard; no local Go build or test is permitted either. Existing Go precommit and coverage receipts remain applicable only while their transitive inputs are unchanged. Do not reclaim a task because a status is old. Current claims, exact manifests, cleanup receipts and decision-page subscriptions are recorded privately.

The authenticated completion-page comment asking why the compiler question was needed has been answered and acknowledged. Obsolete unanswered implementation questions were withdrawn without submitting answers or reviews as the user. ADR-014/015 and the current private checkpoint supersede instructions to wait for those answers. No user behavior exception is inferred.

Next: finish and review managed packaging/qualification, history, verifier and staged lift repairs; publish only coherent owned source; execute affected hosted checks and repair remaining failures. Complete all acceptance before lift/default integration. Resume existing receipts instead of repeating unaffected capacity, daemon or UI delivery.
