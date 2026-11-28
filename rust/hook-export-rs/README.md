`hook-export-rs` provides the prompt-hook authorization check for native callers. It discovers the nearest regular `.cronrc`, consults a real authorization store, and writes the corresponding human or agent warning to a caller-owned sink.

# What It Does

- **Exact warnings:** Preserves human and agent warning bytes, including non-UTF-8 Unix directory names.
- **Real authorization:** Reads the supplied store and current file contents instead of accepting a precomputed status.
- **Caller-owned output:** Makes one write, returns its error, and leaves flushing and process signal handling to the caller.

# How It Works

1. Supply a store, starting directory, explicit agent/home state, and output sink.
2. Discovery walks ancestors until it finds a regular `.cronrc`, following symlinks to regular files.
3. The store inspects that directory. Unauthorized and changed contents produce a warning; other statuses remain quiet.
4. Discovery and store errors return before output. A writer error returns with its original source.

# How it Really Works

- Calls read the filesystem synchronously and reload the supplied store's in-memory records. The hook does not authorize, persist records, create a store lock, install a crontab, or execute tasks.
- A missing file avoids store and writer access. Failed stats and nonregular entries are skipped during discovery.
- Home folding affects only the displayed path. `None` preserves the absolute path; no home environment lookup occurs inside the hook.
- A successful short write is not retried, matching the Go function. The hook does not flush the sink.
- `Error::source()` retains the actual discovery, store, or writer failure. `error_bytes()` preserves raw Unix filename bytes through store and cron-file error contexts; `Display` is lossy for invalid UTF-8.

# Installation

This repository-local library is not published. From another crate under `rust/`, add:

```toml
[dependencies]
hook-export-rs = { path = "../hook-export-rs", default-features = false }
store-rs = { path = "../store-rs", default-features = false }
```

# Quick Start

```rust
use hook_export_rs::export::{Options, handle_hook_export};
use std::{io, path::Path};
use store_rs::store::Store;

fn warn(store_path: &Path, dir: &Path, home: Option<&[u8]>)
    -> Result<(), Box<dyn std::error::Error>>
{
    let store = Store::new(store_path)?;
    handle_hook_export(
        &store, dir, Options { agent: false, home }, &mut io::stderr().lock(),
    )?;
    Ok(())
}
```

# API

| Export | Contract |
| :--- | :--- |
| `export::handle_hook_export(&Store, &Path, Options, &mut impl Write)` | Returns `Result<(), export::Error>`; the sink may be dynamically sized. |
| `export::Options { agent, home }` | Explicit output mode and optional raw home bytes; default is human mode without home folding. |
| `export::Error::{Discovery, Store, Writer}` | Preserves the underlying error, with `error_bytes()`, `raw_os_error()`, and the standard error source. |

# Compatibility

Rust 1.100 is required. Native execution evidence covers Linux x86_64 only. The optional default `bridge` feature exposes the migration JSON/FFI adapter; disable default features for application integration. All twelve genuine migration gates pass, including 104 recorded observations with one approved authorization-JSON diagnostic difference. Other native platforms and application/UI acceptance require parent validation. See the [unit ledger](../units/hook-export.md) for measurements and limits.

# License

See the repository [license](../../LICENSE).
