//! Native run history. Generated bridge exports are optional for plain Rust consumers.
pub mod history;
mod json;
mod metadata;
mod paths;
mod platform;
mod recording;
#[cfg(unix)]
mod removal;
mod time;

#[cfg(all(test, target_os = "linux"))]
#[path = "../tests/support/recorded.rs"]
mod recorded;
