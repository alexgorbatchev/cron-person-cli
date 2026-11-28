include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        if request["fn"] == "GenerateHookScript" {
            return hook_rs::port::generate(
                argument(request, 0).as_bytes(),
                argument(request, 1).as_bytes(),
            )
            .and_then(|bytes| String::from_utf8(bytes).map_err(|error| error.to_string()));
        }
        let shell = hex::decode(argument(request, 0)).map_err(|_| "invalid shell hex")?;
        let binary = hex::decode(argument(request, 1)).map_err(|_| "invalid binary hex")?;
        hook_rs::port::generate(&shell, &binary).map(hex::encode)
    })
}
