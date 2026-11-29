//! Portable direct warning API; the controller owns all filesystem fixtures.
include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        let store = store_rs::store::Store::new(argument(request, 0)).map_err(|e| e.to_string())?;
        let directory = std::path::PathBuf::from(argument(request, 1));
        let home = argument(request, 6);
        let mut output = Vec::new();
        hook_export_rs::export::handle_hook_export(
            &store,
            &directory,
            hook_export_rs::export::Options {
                agent: request["args"][5]
                    .as_bool()
                    .ok_or("boolean agent argument")?,
                home: Some(home.as_bytes()),
            },
            &mut output,
        )
        .map_err(|e| e.to_string())?;
        Ok(json!({"output": hex::encode(output)}).to_string())
    })
}
