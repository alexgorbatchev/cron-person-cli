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

#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
