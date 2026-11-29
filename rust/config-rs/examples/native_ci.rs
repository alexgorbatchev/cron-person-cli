//! Native CI transport over the published configuration API.
include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| match request["fn"].as_str() {
        Some("Defaults") => config_rs::port::defaults(),
        Some("LoadCase") => config_rs::port::load_case(argument(request, 0), argument(request, 1)),
        Some("DefaultPathCase") => config_rs::port::default_path_case(
            argument(request, 0),
            argument(request, 1),
            request["args"][2]
                .as_bool()
                .ok_or("boolean present argument")?,
        ),
        _ => Err("unknown config function".into()),
    })
}
