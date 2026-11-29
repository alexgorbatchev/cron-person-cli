#[path = "build_version.rs"]
mod build_version;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=build_version.rs");
    println!("cargo::rerun-if-env-changed=CRON_PERSON_BUILD_VERSION");
    let version = match std::env::var("CRON_PERSON_BUILD_VERSION") {
        Ok(version) => version,
        Err(std::env::VarError::NotPresent) => build_version::DEFAULT_VERSION.to_owned(),
        Err(error) => return Err(error.into()),
    };
    build_version::validate(&version).map_err(std::io::Error::other)?;
    let target = std::env::var("TARGET")?;
    if target.is_empty()
        || !target
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err("Cargo TARGET is not a valid build identity".into());
    }
    println!("cargo::rustc-env=CRON_PERSON_BUILD_VERSION={version}");
    println!("cargo::rustc-env=CRON_PERSON_BUILD_TARGET={target}");
    Ok(())
}
