//! Native helper probe usable with default features disabled.
use bootstrap_rs::bootstrap;
use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<OsString> = std::env::args_os().collect();
    let result = match args[1].to_str() {
        Some("command") => bootstrap::command_output(Path::new(&args[2]), &args[3], &args[4..]),
        Some("bootstrap") => bootstrap::bootstrap(Path::new(&args[2]), Path::new(&args[3])),
        _ => return Err("invalid operation".into()),
    };
    let (value, error) = match result {
        Ok(value) => (value, Vec::new()),
        Err(error) => (Vec::new(), error.0),
    };
    // Hex has no JSON metacharacters; keep this plain-feature probe dependency-free.
    writeln!(io::stdout(), "[\"{}\",\"{}\"]", hex(&value), hex(&error))?;
    Ok(())
}
