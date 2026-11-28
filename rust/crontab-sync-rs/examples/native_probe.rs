//! Standalone native consumer: no bridge feature or ABI is involved.
#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use crontab_rs::native::SystemCrontab;
    use crontab_sync_rs::sync;
    use std::{env, fs, path::PathBuf};
    use store_rs::store::Store;

    let args: Vec<_> = env::args_os().collect();
    if args.len() < 5 {
        return Err("expected operation, store, executable and configuration paths".into());
    }
    let state = store_rs::store::absolute(&PathBuf::from(&args[2]))?;
    let store = if args[1] == "uninstall" {
        None
    } else {
        Some(Store::new(&state)?)
    };
    if let Some(marker) = env::var_os("PROBE_STARTED").filter(|value| !value.is_empty()) {
        fs::write(marker, [])?;
    }
    let bin = PathBuf::from(&args[3]);
    let config = PathBuf::from(&args[4]);
    let system = SystemCrontab::inherited()?;
    let mut block = Vec::new();
    let mut count = 0;
    let mut skipped = 0;
    let result = match args[1].to_str() {
        Some("allow") if args.len() == 6 => store
            .as_ref()
            .ok_or("store required")?
            .allow(PathBuf::from(&args[5]))
            .map(|_| ())
            .map_err(sync::Error::Store),
        Some("preview" | "generate") => {
            sync::preview(store.as_ref().ok_or("store required")?, &bin, &config).map(|value| {
                block = value.block;
                count = value.scheduled;
                skipped = value.skipped.len();
            })
        }
        Some("sync") => sync::sync(
            store.as_ref().ok_or("store required")?,
            &bin,
            &config,
            &system,
        )
        .map(|value| {
            count = value.scheduled;
            skipped = value.skipped.len();
        }),
        Some("uninstall") => sync::uninstall(state.parent().ok_or("store parent")?, &system),
        _ => return Err("unknown operation".into()),
    };
    let (message, errno) = result.err().map_or((Vec::new(), 0), |error| {
        (error.error_bytes(), error.raw_os_error().unwrap_or(0))
    });
    println!(
        "{}",
        serde_json::json!({
            "block": hex::encode(block), "count": count, "skipped": skipped,
            "error": hex::encode(message), "errno": errno,
        })
    );
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("the qualified native SystemCrontab process API is Unix-only");
    std::process::exit(2);
}
