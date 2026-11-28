//! Snapshot-based generation and serialized system crontab updates.
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
pub mod sync;
#[cfg(feature = "bridge")]
pub use bridge::*;
