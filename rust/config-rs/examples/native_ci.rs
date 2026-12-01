//! Native CI transport over the published configuration API.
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
    serve(|request| match request["fn"].as_str() {
        Some("Defaults") => config_rs::port::defaults(),
        Some("LoadCase") => config_rs::port::load_case(argument(request, 0), argument(request, 1)),
        Some("DefaultPathCase") => config_rs::port::default_path_case(
            argument(request, 0),
            argument(request, 1),
            request["args"][2]
                .as_bool()
                .ok_or("boolean present argument")?,
        ),
        _ => Err("unknown config function".into()),
    })
}
