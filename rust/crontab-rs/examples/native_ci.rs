include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        let existing = hex::decode(argument(request, 1)).map_err(|_| "invalid existing hex")?;
        let managed = hex::decode(argument(request, 2)).map_err(|_| "invalid managed hex")?;
        match argument(request, 0).as_str() {
            "remove" => crontab_rs::native::remove_block(&existing),
            "merge" => crontab_rs::native::merge_crontab(&existing, &managed),
            _ => return Err("unknown text operation".into()),
        }
        .map(hex::encode)
        .map_err(|error| error.to_string())
    })
}
