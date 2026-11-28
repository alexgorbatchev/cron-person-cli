//! Isolate generated FFI exports while keeping the native port available to Rust consumers.
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;

#[cfg(not(feature = "bridge"))]
pub mod port;
