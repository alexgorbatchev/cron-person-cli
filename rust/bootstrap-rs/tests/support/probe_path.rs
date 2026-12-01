pub fn probe() -> &'static str {
    static PATH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let path = std::env::var_os("BOOTSTRAP_RUST_PROBE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                let executable = std::env::current_exe().expect("test executable path");
                executable
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .join("examples")
                    .join(format!("bootstrap-probe{}", std::env::consts::EXE_SUFFIX))
            });
        assert!(path.is_file(), "native probe missing: {}", path.display());
        path.into_os_string()
            .into_string()
            .expect("native probe path is UTF-8")
    })
    .as_str()
}
