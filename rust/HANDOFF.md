---
created_on: 2026-11-25 07:38
last_modified: 2026-11-30 11:04
status: current
---

# Migration resume point

Read [MAP](MAP.md), [accepted decisions](DECISIONS.md), the [validation plan](research/migration-plan.md) and the rust-anything whole-app skill. The private tracker owns claims and execution identity; source records do not transfer ownership.

The complete rewrite remains authorized and unfinished. Default builds, installed application and `main` remain Go. Do not cut over, publish a tagged release or change the installed development override before the accepted checks pass. Candidate source is published on `fix/4613-native-platform-parity`; execution receipts below qualify only their stated revisions.

## Executed evidence

- Linux assembled replay at `daee15e`: actual Go 556/556; Rust 538 exact plus 18 exact approved differences, zero unexpected differences and zero recorded-case fallbacks. HTTP replay passes 337/337 with zero fallbacks. The full unfiltered application suite passes, including the custom-TZif history regression.
- Native dashboard: 337/337 fresh Go/Rust HTTP comparisons pass. Fresh actual Go/Rust browser and terminal captures at `0d1865d` have 34/34 byte-identical PNGs, four matching help texts and 26 matching browser geometries without horizontal overflow. CRUD filesystem assertions and independent blind screenshot review pass. Both servers, browser and owned fixtures are cleaned up.
- [Six-host release qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46317517282) at `fd7439c` passes all six native build/execution jobs and existing Go verification of twelve archive aliases. Native ARM64 Linux output is musl/static. This does not qualify the unfinished Rust published-release verifier or change release defaults.
- [Capacity](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319943181) at `0d1865d` passes all 15 actual CLI workloads at 10/100/1000 directories, five paired samples plus warmup, with zero fallback. At 1000 directories task-list medians are Go 484.54ms/Rust 54.18ms; these are workload measurements, not a universal speed claim.
- [Real Debian cron](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46319944729) at `0d1865d` passes all 16 Go/Rust stages, including five real minute boundaries per implementation, upgrades, moved executable, changed/revoked refusal and preserved personal entries. Owned containers are removed.
- [Library native R12](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46328731386) at `b596a18` passes both Linux and macOS hosts. Both Windows hosts fail only the ten held system-crontab process cases per feature mode. Windows history passes 3,971 original comparisons, 20 lifecycle checks and four root contracts. This does not establish native application history acceptance.
- [Application coverage R5](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46488959751) at `daee15e` passes the full unfiltered suite, genuine CLI/HTTP/process consumers and coverage: 3,571/3,770 production lines (94.72%) and 346/379 functions (91.29%) across all 22 Linux application source files. Two Windows-only files have audited conditional exclusions. The same run passes ordinary Go tests, vet and the per-package 90% coverage gate.
- [Application native R6](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46488954762) at `daee15e` passes actual Go timezone comparisons on all six hosts and all seven portable history tests on the four Unix hosts. Every host fails strict Clippy on constant-size chunk iteration; both Windows hosts additionally fail the output-directory read diagnostic. Source repairs in `e60f71b` use array chunks and Go-compatible Windows read-only open flags; hosted validation is required.
- [Managed dashboard qualification](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46484106733) at `271c9bb` passes 140/140 genuine comparisons, all twelve gates, zero shadow mismatches, default/plain tests and strict Clippy, and four 337/337 HTTP controls. Both fresh managed recordings match ordinary cgo-enabled Go byte for byte. Canonical historical recordings and installed tooling remain unchanged.

## Active qualification and remaining work

The actual results above supersede older pending-run statements and repaired coverage-accounting failures. Preserve those historical failed reports. Coverage success remains distinct from passing the full application suite.

The history candidate preserves original custom-TZif and local-time behavior through licensed source-derived timezone handling and routes Windows history/log/follow natively. Independent source review, 60 Python controller tests, compilation, six-host timezone comparisons and Linux application coverage pass at their recorded revisions. Complete native acceptance remains blocked by the two narrow R6 failures above; the published repair must pass fresh hosted checks. Direct-description timezone-library approval does not cover history formatting. Keep enabled regressions and exact comparisons. Build identity and supported flags are documented in [the history reference contract](reference/history-timezone/BUILD-IDENTITY.md).

Windows system-crontab production changes remain held until the implementation meets the unchanged three-times-plus-fifty size allowance and genuine gates. No increased allowance was approved. Simplify the implementation while preserving tests and source attribution, then execute both Windows hosts. Earlier library or slice coverage does not establish complete application acceptance.

The managed-reference runtime has reviewed signal/consumer/lease cleanup, bounded first-party coverage and passing hosted pure-Go dashboard qualification. ADR-014's ordinary cgo-enabled control matches every staged observation. The fixture benchmark measures 8.429 times Go throughput at that fixture/process boundary only; it makes no whole-application performance claim. Installed tooling remains unchanged. Final application lift must genuinely refresh its own original records. Managed cgo builds remain explicitly rejected; no native SDK provenance is claimed.

The installed lift generator flattens nested routes and omits dependency features. Preserve the custom dispatcher and actual dependency closure through an opt-in staged tool extension; this internal implementation choice is settled by ADR-015. Reconcile managed provenance, registrations and `PORT_MAP.md` before lift. Preserve original recordings, exact approved differences and kill switches until lift succeeds.

The [standalone verifier R3](https://github.com/alexgorbatchev/cron-person-cli/actions/runs/46331417100) builds and passes strict Clippy. Seventeen native tests pass; the raw-byte authorization contract fails before sending a request. Genuine replay retains 17 stable decoder differences and one unstable original error-order case among 256 inputs. Preserve stable behavior and raw header bytes through maintained parser/transport adaptation. Compare the complete error multiset only for that single demonstrated Go map-order case; every other byte/status comparison stays exact. These internal repairs are source work, not new waivers. Coverage, shadow/benchmark, six-host execution and all twelve actual archive checks remain required before replacing the Go verifier.

## Resources and continuation

The hard aggregate limit is 5,000,000,000 allocated bytes across `rust/`, `.state/`, `.tmp/` and `.cache/`, deduplicated by inode. No local Rust build, tests, Clippy, coverage or dependency fetch is authorized. Source formatting and offline metadata are allowed. Use hosted qualification for execution, preserve normal incremental caches, and retain private ownership/evidence receipts under `.state/`.

Use `uv run --no-project python` for native harnesses. The current allocation is above the local execution guard; no local Go build or test is permitted either. Existing Go precommit and coverage receipts remain applicable only while their transitive inputs are unchanged. Do not reclaim a task because a status is old. Current claims, exact manifests, cleanup receipts and decision-page subscriptions are recorded privately.

The authenticated completion-page comment asking why the compiler question was needed has been answered and acknowledged. Obsolete unanswered implementation questions were withdrawn without submitting answers or reviews as the user. ADR-014/015 and the current private checkpoint supersede instructions to wait for those answers. No user behavior exception is inferred.

Next: validate the published history follow-up; finish and freshly review verifier, staged lift and held Windows crontab repairs; publish only coherent owned source and execute affected hosted checks. Complete all acceptance before lift/default integration. Resume existing receipts instead of repeating unaffected capacity, daemon or UI delivery.
