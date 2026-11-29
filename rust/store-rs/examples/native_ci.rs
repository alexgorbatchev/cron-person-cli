//! Reuse the genuine native fixture; do not mirror authorization behavior.
#[path = "../tests/support/fixture.rs"]
mod fixture;
include!("../../reference/native-ci/transport.rs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serve(|request| fixture::run(&argument(request, 0)))
}
