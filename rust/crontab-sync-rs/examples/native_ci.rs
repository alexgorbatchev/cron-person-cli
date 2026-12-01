//! Portable direct preview API; system-crontab support remains explicitly Unix-only.
// Shared migration transport: rust/reference/native-ci/transport.rs
// Line-oriented subprocess transport shared by migration-only Rust probes.
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn serve(
    call: impl Fn(&Value) -> Result<String, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let reply = match call(&request) {
            Ok(value) => json!({"ok": value}),
            Err(error) => json!({"error": error}),
        };
        writeln!(io::stdout(), "{reply}")?;
    }
    Ok(())
}

fn argument(request: &Value, index: usize) -> String {
    request["args"][index]
        .as_str()
        .expect("string fixture argument")
        .to_owned()
}
// End shared migration transport.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        let store = store_rs::store::Store::new(argument(request, 0)).map_err(|e| e.to_string())?;
        let directory = std::path::PathBuf::from(argument(request, 1));
        if argument(request, 2) == "allow" {
            store.allow(directory).map_err(|e| e.to_string())?;
            return Ok("true".into());
        }
        let value = crontab_sync_rs::sync::preview(
            &store,
            std::path::Path::new(&argument(request, 3)),
            std::path::Path::new(&argument(request, 4)),
        )
        .map_err(|e| e.to_string())?;
        Ok(
            json!({"block": hex::encode(value.block), "count": value.scheduled,
                  "skipped": value.skipped.len()})
            .to_string(),
        )
    })
}
