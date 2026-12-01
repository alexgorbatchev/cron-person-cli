//! Portable direct warning API; the controller owns all filesystem fixtures.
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
        let home = argument(request, 6);
        let mut output = Vec::new();
        hook_export_rs::export::handle_hook_export(
            &store,
            &directory,
            hook_export_rs::export::Options {
                agent: request["args"][5]
                    .as_bool()
                    .ok_or("boolean agent argument")?,
                home: Some(home.as_bytes()),
            },
            &mut output,
        )
        .map_err(|e| e.to_string())?;
        Ok(json!({"output": hex::encode(output)}).to_string())
    })
}
