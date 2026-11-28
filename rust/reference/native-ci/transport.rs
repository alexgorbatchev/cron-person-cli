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
