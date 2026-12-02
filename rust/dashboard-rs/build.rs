//! Embed the committed frontend without requiring Bun on native build hosts.
use std::{env, error::Error, fs, path::Path};

fn assets(root: &Path, directory: &Path, source: &mut String) -> Result<(), Box<dyn Error>> {
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            assets(root, &path, source)?;
            continue;
        }
        if !entry.file_type()?.is_file() {
            return Err(
                format!("dashboard asset must be a regular file: {}", path.display()).into(),
            );
        }
        let name = path
            .strip_prefix(root)?
            .to_str()
            .ok_or("non-UTF-8 asset path")?
            .replace('\\', "/");
        let mime = match path.extension().and_then(|extension| extension.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("txt") => "text/plain; charset=utf-8",
            _ => return Err(format!("unsupported dashboard asset type: {name}").into()),
        };
        source.push_str(&format!(
            "({:?}, include_bytes!({:?}), {mime:?}),\n",
            format!("/{name}"),
            path
        ));
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR")?)
        .join("../../cmd/cron-person/dashboard-assets")
        .canonicalize()?;
    println!("cargo:rerun-if-changed={}", root.display());
    let mut source = "const ASSETS: &[(&str, &[u8], &str)] = &[\n".to_owned();
    assets(&root, &root, &mut source)?;
    source.push_str("];");
    fs::write(
        Path::new(&env::var("OUT_DIR")?).join("dashboard-assets.rs"),
        source,
    )?;
    Ok(())
}
