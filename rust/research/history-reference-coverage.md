---
created_on: 2026-11-25 10:03
last_modified: 2026-11-28 08:50
status: current
---

# History reference coverage

This report records the Go reference coverage boundary for migration maintainers.
Ordinary own-package tests pass the unchanged 90% statement gate on Linux amd64
with Go 1.26.11. No `-coverpkg`, source exclusions, custom counters or subprocess
profile merging contributes to these results.

| Package | Covered statements | Coverage |
| --- | ---: | ---: |
| `rust/reference/history` | 109/120 | 90.8% |
| `rust/reference/history-native` | 112/117 | 95.7% |

The adapter tests replay all 3,971 recorded calls against actual production
history operations. The five exports cover task identity, store-directory
resolution, metadata decoding, duration and recording scenarios. The scenarios
start real recordings, capture raw bytes, obtain actual process exit/signal
errors, finalize or reject records and read persisted metadata, output and lists.
Only observed random IDs, timestamps and fixture paths receive normalization.

The native helper tests cover success, exit 7, signals, rejection, startup
failure, interleaved/non-UTF-8 output, warnings, filtering, retention deletion,
tail/follow cancellation, writer failures and protocol errors. Separate processes
exercise normal finish, abandonment, SIGKILL, EOF, malformed input and oversized
scanner tokens. Fresh lock descriptors verify OS-held contention before exit and
release afterward. Abrupt runs retain running metadata and are read as
interrupted. Cleanup terminates owned process groups and reaps children before
removing fixtures. A standalone helper smoke test also passes.

| Check | Seconds | Result |
| --- | ---: | --- |
| Race-enabled package tests and exact corpus replay | 4.613 | Pass |
| Existing root coverage checker on the resulting profile | 0.617 | Pass |
| Scoped `go vet` | 0.097 | Pass |
| Standalone build/protocol smoke including cleanup | 0.294 | Pass |

Eleven adapter and five native-helper statements remain outside the ordinary
profile. Adapter omissions include recording/snapshot/finalization error returns
and stream-write errors that production writers defer until finalization.
Separate processes exercise malformed holder input, abandonment and scanner
failure without merging their counters. Child-start failure remains outside
that profile. These omissions do not change the denominator or threshold.

Tests own system-temporary fixtures; compilation uses invocation-owned project
scratch. Before/after audits find no surviving fixture, helper or child. Retained
logs and profiles occupy less than 1 MB; normal caches remain intact. This Go
coverage result establishes neither Rust parity nor native macOS/Windows
acceptance. Current Rust gates, source attribution and application integration
limits belong in the [history ledger](../units/history.md).
