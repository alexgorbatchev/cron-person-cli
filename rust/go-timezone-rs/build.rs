fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=GOROOT");
    let root = match std::env::var("GOROOT") {
        Ok(root) => root,
        Err(std::env::VarError::NotPresent)
            if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") =>
        {
            String::new()
        }
        Err(error) => {
            return Err(format!("Supply the pinned Go reference's linked GOROOT: {error}").into());
        }
    };
    // Qualification captures the audited Go 1.26.11 identity before Cargo. This
    // script never executes Go or guesses an installed/default toolchain root.
    if root.contains(['\r', '\n']) {
        return Err("linked GOROOT contains an invalid build-output newline".into());
    }
    println!("cargo::rustc-env=GO_TIMEZONE_COMPILED_GOROOT={root}");
    Ok(())
}
