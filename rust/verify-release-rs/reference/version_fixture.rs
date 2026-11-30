//! Process fixture only; never part of the installed verifier.
use base64::Engine;
use serde::Deserialize;
use std::io::Write;

#[derive(Deserialize)]
struct Reply {
    stdout: String,
    stderr: String,
    status: i32,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().skip(1).collect::<Vec<_>>() != ["--version"] {
        std::process::exit(97);
    }
    let path = std::env::current_exe()?.with_extension("fixture");
    let reply: Reply = serde_json::from_slice(&std::fs::read(path)?)?;
    let decode = |text: &str| base64::engine::general_purpose::STANDARD.decode(text);
    std::io::stdout().write_all(&decode(&reply.stdout)?)?;
    std::io::stderr().write_all(&decode(&reply.stderr)?)?;
    std::process::exit(reply.status);
}
