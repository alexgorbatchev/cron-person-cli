//! Portable direct preview API; system-crontab support remains explicitly Unix-only.
include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        let store = store_rs::store::Store::new(argument(request, 0)).map_err(|e| e.to_string())?;
        let directory = std::path::PathBuf::from(argument(request, 1));
        if argument(request, 2) == "allow" {
            store.allow(directory).map_err(|e| e.to_string())?;
            return Ok("true".into());
        }
        let value = crontab_sync_rs::sync::preview(
            &store,
            std::path::Path::new(&argument(request, 3)),
            std::path::Path::new(&argument(request, 4)),
        )
        .map_err(|e| e.to_string())?;
        Ok(
            json!({"block": hex::encode(value.block), "count": value.scheduled,
                  "skipped": value.skipped.len()})
            .to_string(),
        )
    })
}
