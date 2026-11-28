`cronrc-rs` implements the native cronrc parsing, file and English-description boundary for the Rust migration. All 830 recordings pass comparison, including the unchanged 777 original observations and one explicitly approved replacement of an inherited description panic with an error.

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

Direct descriptions preserve Go's timezone-prefix diagnostics for empty names, `UTC`, `Local` and lexically invalid names. They check the original five-token count first and normalize Sunday before reporting the remaining four fields. Ordinary cronrc parsing continues to treat these lines as environment assignments. Named IANA zones and custom `ZONEINFO` data remain an exact-compatibility gap; the crate does not load a timezone database.

Linux execution with Rust 1.100.0 is verified. Native macOS, Windows, other release architectures and an older compiler are unverified. Recordings establish the tested contract, not exhaustive equivalence: the [unit ledger](../units/cronrc.md) records platform limits, measurements and parent integration work.

## License

See the repository [license](../../LICENSE) and the retained [third-party notices](THIRD-PARTY-NOTICES.md).
