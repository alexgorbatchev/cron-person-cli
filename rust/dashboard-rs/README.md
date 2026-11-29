`dashboard-rs` serves the local cron-person dashboard for native Rust consumers. It bundles the existing frontend and provides document CRUD with revision checks and the authorization store.

# What It Does

- **Local access:** Binds IPv4 loopback and generates a token in the startup URL.
- **Bundled interface:** Serves the existing dashboard assets without an external asset directory.
- **Document editing:** Reads, creates, replaces, approves, denies and deletes per-directory `.cronrc` files.
- **Concurrent edits:** Rejects stale revisions and serializes API operations within a dashboard instance.

# How It Works

1. Construct an authorization store and bind a server to a loopback port.
2. Write its URL to the caller's output and open that URL in a browser.
3. Supply a shutdown future when serving; the server closes its listener and drains connections for up to five seconds.

# How it Really Works

1. API requests require the URL's token in `X-Dashboard-Token`; a supplied `Origin` must equal the request's HTTP host origin. Static assets do not require the token.
2. Reads return the current content, revision and approval status. Mutations compare the supplied revision before changing files or authorization records.
3. New files use exclusive creation. Replacements use a temporary file in the same directory, retain permissions and reject symbolic links. Deletion revokes authorization before removing the file.
4. Filesystem work runs outside asynchronous connection handling. A dashboard instance serializes all API operations; separate instances retain the store's process-lock behavior.

# Installation

This package is an unpublished member of this repository. From a sibling crate under `rust/`, use:

```toml
[dependencies]
dashboard-rs = { path = "../dashboard-rs", default-features = false }
store-rs = { path = "../store-rs", default-features = false }
tokio = { version = "1.54.1", features = ["macros", "rt-multi-thread", "signal"] }
```

# Quick Start

```rust,no_run
use dashboard_rs::dashboard::Server;
use store_rs::store::Store;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::new(store_rs::store::default_store_path()?)?;
    let server = Server::bind(store, 8080).await?;
    server.write_url(&mut std::io::stdout())?;
    server.serve(async { let _ = tokio::signal::ctrl_c().await; }).await?;
    Ok(())
}
```

# API

| Export | Behavior |
| :--- | :--- |
| `Server::bind(store, port).await` | Opens `127.0.0.1:port`; port zero chooses an available port. Returns an I/O error on bind or token-generation failure. |
| `Server::url()` | Returns the loopback URL including its token fragment. |
| `Server::write_url(output)` | Writes `url: <URL>\n` and flushes; propagates write and flush failures. |
| `Server::local_addr()` | Returns the bound address. |
| `Server::serve(shutdown).await` | Serves until shutdown or a listener failure and drains owned connections. |
| `Dashboard::new(store, token)` | Constructs handlers with a caller-supplied token; useful for an existing server. |
| `Arc<Dashboard>::router()` | Returns the dashboard router with security, static-file and API behavior. |

# Compatibility

An earlier source snapshot passed Linux x64 native checks. The current range-parser repair and application wiring require hosted requalification; native macOS/Windows acceptance remains pending. The optional default bridge exists for migration verification; native consumers disable default features. The [unit ledger](../units/dashboard.md) records the exact evidence and remaining migration gates. [Source notices](NOTICES.md) cover adapted Go HTTP behavior; embedded frontend notices remain served with the original assets.

# License

See [LICENSE](../../LICENSE).
