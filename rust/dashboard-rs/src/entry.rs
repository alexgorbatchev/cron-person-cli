//! Embedded dashboard HTTP runtime, independent of the migration bridge.
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
mod assets;
pub mod dashboard;
mod document;
