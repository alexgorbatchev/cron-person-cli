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
        if request["fn"] == "GenerateHookScript" {
            return hook_rs::port::generate(
                argument(request, 0).as_bytes(),
                argument(request, 1).as_bytes(),
            )
            .and_then(|bytes| String::from_utf8(bytes).map_err(|error| error.to_string()));
        }
        let shell = hex::decode(argument(request, 0)).map_err(|_| "invalid shell hex")?;
        let binary = hex::decode(argument(request, 1)).map_err(|_| "invalid binary hex")?;
        hook_rs::port::generate(&shell, &binary).map(hex::encode)
    })
}
