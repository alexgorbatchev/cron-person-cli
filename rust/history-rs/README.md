# history-rs

Native Rust implementation of `internal/history`: recording, persisted metadata,
output capture, OS-lock liveness, listing, pruning, tailing and following. Raw Go
strings use `history::GoString` so paths, commands and output retain arbitrary
bytes on Unix. Task execution remains the caller's responsibility; pass its
actual outcome to `Recording::finish` through `history::TaskError`.

Rust consumers disable the default bridge feature:

```toml
history-rs = { path = "../history-rs", default-features = false }
```

Use `history_rs::history::{Log, StartOptions, Context, Filter, Retention}`. The
crate depends on the native `filelock-rs` API with its bridge disabled. The
default `bridge` feature enables the generated JSON dispatcher and the five
data/scenario adapters used by rust-anything; it is unnecessary for application
integration.

Use `Log::follow` for generic writers, or `Log::follow_file` with an owned
`std::fs::File` and its diagnostic path when following into a real file
descriptor. The latter preserves native file-copy errors, including Linux
`copy_file_range` context, and falls back for append-mode or unsupported
transfers. `Error::is_broken_pipe` retains the underlying error kind so callers
can preserve their established pipe behavior.

The Go references call production history code. Recorded comparisons, native
cross-process tests and core-inclusive coverage are documented in
[`../units/history.md`](../units/history.md). All twelve unit gates pass with
the [reviewed production-source accounting](../tooling/README.md). Application
integration remains pending; Linux evidence does not qualify macOS or Windows.

From the repository root:

```sh
cargo test --manifest-path rust/history-rs/Cargo.toml -- --test-threads=1
rust-anything build rust/history-rs
rust-anything diff rust/history-rs
rust-anything bench rust/history-rs
rust-anything gate rust/history-rs
```

Native tests run Python with `uv run --no-project python` from the repository
root, using the shared `.venv`. Test fixtures use system temporary directories;
Go build scratch uses an invocation-owned directory under `.tmp`.
