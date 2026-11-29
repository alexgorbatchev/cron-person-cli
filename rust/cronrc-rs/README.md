`cronrc-rs` implements the native cronrc parsing, file and English-description boundary for the Rust migration. All 878 recordings pass comparison, including the unchanged 777 original observations, the approved description panic-to-error change and twelve exact approved timezone diagnostics.

## What It Does

- Parses environment assignments and tasks while retaining command and environment bytes.
- Hashes original bytes and bounds regular-file reads at 1 MiB.
- Validates system-crontab fields in source order and describes supported schedules in English with 24-hour times.

## How It Works

Native consumers use `port::native::{parse, parse_file, Task, CronFile, quote}` and `port::raw` for hashing, bounded reads and discovery. Set `default-features = false` when depending on this crate to omit generated FFI symbols. The default `bridge` feature retains the executable original-versus-port comparison boundary.

## How it Really Works

The grammar derives from robfig/cron v3.0.1; the reachable English formatter derives from lnquy/cron v1.1.1. It preserves field-error order, Sunday normalization, numeric masks, compact intervals and the application's separate DOM/DOW description clauses. There is no scheduler. `Describe("0 9 * ? *")` returns a description error instead of the original panic. The original observation remains in the corpus.

File reads follow symlinks, reject nonregular files and use nonblocking opens on Unix. Stream parsing and raw-file parsing intentionally use different hash inputs. `quote` exposes the shared Go-style byte-string quoting implementation for native consumers.

## Compatibility

Direct descriptions preserve Go's timezone-prefix diagnostics for empty names, `UTC`, `Local` and lexically invalid names. They check the original five-token count first and normalize Sunday before reporting the remaining four fields. Ordinary cronrc parsing continues to treat these lines as environment assignments.

Other timezone lookups use Jiff 1.0.3 with its bundled database. A nonempty `ZONEINFO` selects an explicit TZif directory instead; ZIP archives and Go's fallback search are unsupported. Lookup, custom-file validation and loader diagnostics follow the approved Rust-library behavior. The twelve additional corpus exceptions contain actual observed results. `rust/reference/cronrc-timezone-check.py` compares both native loaders in six isolated environments, including a valid custom TZif, corrupt data, missing/empty directories and a stored ZIP archive; its checked Linux recording contains 138 observations.

Linux execution with Rust 1.100.0 is verified. Native macOS, Windows, other release architectures and an older compiler are unverified. Recordings establish the tested contract, not exhaustive equivalence: the [unit ledger](../units/cronrc.md) records platform limits, measurements and parent integration work.

## License

See the repository [license](../../LICENSE) and the retained [third-party notices](THIRD-PARTY-NOTICES.md).
