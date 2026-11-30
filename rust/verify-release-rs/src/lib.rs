//! Read-only verification of published release workflows, assets and executables.
mod api_json;
pub mod archive;
pub mod buildinfo;
pub mod compat;
pub mod config_string;
mod config_yaml;
mod gzip_diagnostic;
mod json_wire;
pub mod native;
mod proxy;
mod timestamp;
pub mod transport;
pub mod verifier;

use std::ffi::OsString;
use std::io::Write;

/// Preserve the original positional-only interface and its usage/status contract.
pub fn run(
    args: impl IntoIterator<Item = OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let args: Vec<_> = args.into_iter().collect();
    if args.len() != 2 {
        let _ = writeln!(err, "usage: verify-release <tag>");
        return 2;
    }
    let command = clap::Command::new("verify-release")
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            clap::Arg::new("tag")
                .value_parser(clap::builder::OsStringValueParser::new())
                .allow_hyphen_values(true)
                .required(true),
        );
    // Go's interface accepts one literal argument, including "--" and "--help".
    let matches =
        match command.try_get_matches_from([args[0].clone(), "--".into(), args[1].clone()]) {
            Ok(matches) => matches,
            Err(_) => {
                let _ = writeln!(err, "usage: verify-release <tag>");
                return 2;
            }
        };
    let Some(tag) = matches.get_one::<OsString>("tag") else {
        let _ = writeln!(err, "usage: verify-release <tag>");
        return 2;
    };
    let result = verifier::Verifier::production(out)
        .and_then(|mut verifier| verifier.verify(compat::os_bytes(tag)));
    match result {
        Ok(()) => 0,
        Err(error) => {
            let _ = err.write_all(b"FAIL: ");
            let _ = err.write_all(error.as_bytes());
            let _ = err.write_all(b"\n");
            1
        }
    }
}
