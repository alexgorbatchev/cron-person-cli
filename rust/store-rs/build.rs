use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
};

fn main() {
    // Cargo supplies an absolute OUT_DIR below the target profile's build directory.
    // The bridge uses the debug helper built by its mandatory Cargo tests, including
    // when rust-anything subsequently builds only the release shared library.
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo supplies OUT_DIR"));
    let profile = output
        .ancestors()
        .find(|path| path.file_name() == Some(OsStr::new("build")))
        .and_then(Path::parent)
        .expect("Cargo OUT_DIR is below the profile build directory");
    let suffix = if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        ".exe"
    } else {
        ""
    };
    let target = profile
        .parent()
        .expect("Cargo profile has a target directory");
    println!(
        "cargo::rustc-env=CRON_PERSON_STORE_PROBE={}",
        target
            .join("debug")
            .join(format!("store-probe{suffix}"))
            .display()
    );
}
