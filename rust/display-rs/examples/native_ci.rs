include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| {
        let value = argument(request, 0);
        let home = argument(request, 1);
        let present = request["args"][2]
            .as_bool()
            .expect("boolean fixture argument");
        match request["fn"].as_str() {
            Some("PathBytes") => display_rs::port::path_bytes(value, home, present),
            Some("ErrorBytes") => display_rs::port::error_bytes(value, home, present),
            _ => Err("unknown display operation".into()),
        }
    })
}
