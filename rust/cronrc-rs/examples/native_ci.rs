//! Native CI transport over the published parser and description adapters.
include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| match request["fn"].as_str() {
        Some("Describe") => cronrc_rs::port::describe(argument(request, 0)),
        Some("Hash") => cronrc_rs::port::hash(argument(request, 0)),
        Some("ParseBytes") => cronrc_rs::port::parse_bytes(argument(request, 0)),
        Some("FileCase") => cronrc_rs::port::file_case(argument(request, 0), argument(request, 1)),
        _ => Err("unknown cronrc function".into()),
    })
}
