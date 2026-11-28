//! Generated FFI symbols are present only for bridge consumers.
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
#[cfg(not(feature = "bridge"))]
pub mod port;
