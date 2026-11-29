# Port map: cron-person-cli-go

12 of 29 units have a Rust port; no original changed since it was recorded.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `rust/reference/bootstrap/bootstrap.go` | `rust/bootstrap-rs` | `Scenario` | - | 169 | 169/169 | unchanged |
| `rust/reference/config/config.go` | `rust/config-rs` | `Defaults`, `LoadCase`, `DefaultPathCase` | - | 892 | 892/892 | unchanged |
| `rust/reference/cronrc/cronrc.go` | `rust/cronrc-rs` | `Describe`, `FileCase`, `Hash`, `ParseBytes` | - | 878 | 878/878 | unchanged |
| `rust/reference/crontab-sync/crontab_sync.go` | `rust/crontab-sync-rs` | `Scenario` | - | 234 | 234/234 | unchanged |
| `rust/reference/crontab/crontab.go` | `rust/crontab-rs` | `Text`, `Process` | - | 1793 | 1793/1793 | unchanged |
| `rust/reference/display/` | `rust/display-rs` | `FormatPath`, `FormatErrorText`, `PathBytes`, `ErrorBytes` | - | 1975 | 1975/1975 | unchanged |
| `rust/reference/filelock/` | `rust/filelock-rs` | `Scenario` | - | 62 | 62/62 | unchanged |
| `rust/reference/history/history.go` | `rust/history-rs` | `TaskIDBytes`, `StoreDirBytes`, `DecodeRun`, `Scenario`, `DurationRun` | - | 3971 | 3971/3971 | unchanged |
| `rust/reference/hook-export/hook_export.go` | `rust/hook-export-rs` | `Scenario` | - | 104 | 104/104 | unchanged |
| `rust/reference/hook/` | `rust/hook-rs` | `GenerateHookScript`, `GenerateHookBytes` | - | 468 | 468/468 | unchanged |
| `rust/reference/runner/runner.go` | `rust/runner-rs` | `Scenario` | - | 318 | 318/318 | unchanged |
| `rust/reference/store/store.go` | `rust/store-rs` | `Scenario` | - | 93 | 93/93 | unchanged |

## Whole app

| Glue | Runs |
| --- | --- |
| `rust/app/src/units/crontab.rs` | Rust, handing some cases to the original |
| `rust/app/src/units/hook.rs` | Rust, handing some cases to the original |
| `rust/app/src/units/hook_export.rs` | Rust only |
| `rust/app/src/units/inspection.rs` | Rust, handing some cases to the original |
| `rust/app/src/units/store.rs` | Rust, handing some cases to the original |

## Not ported yet

In the order `analyze` suggests.

| Unit | Status | Lines | Exports | Readiness |
| --- | --- | ---: | ---: | ---: |
| `internal/display/` | ready | 51 | 2 | 92 |
| `internal/config/` | ready | 69 | 3 | 87 |
| `internal/crontab/` | ready | 237 | 8 | 65 |
| `internal/hook/` | ready | 83 | 2 | 87 |
| `rust/reference/crontab/probe/` | ready | 54 | 0 | 94 |
| `rust/reference/store-native/` | ready | 90 | 0 | 85 |
| `scripts/` | ready | 73 | 0 | 88 |
| `rust/reference/runner-native/` | ready | 64 | 0 | 76 |
| `rust/reference/bootstrap/driver/` | ready | 3 | 0 | 100 |
| `internal/filelock/` | caution | 57 | 7 | 70 |
| `internal/runner/` | caution | 276 | 1 | 50 |
| `internal/store/` | caution | 434 | 2 | 40 |
| `scripts/verify-release/` | ready | 428 | 0 | 53 |
| `rust/reference/history-native/` | ready | 195 | 0 | 62 |
| `internal/cronrc/` | caution | 339 | 6 | 29 |
| `internal/history/` | caution | 645 | 3 | 13 |
| `cmd/cron-person/` | caution | 1623 | 0 | 0 |

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
