//! Native prompt-hook authorization warnings, with an optional migration bridge.
pub mod export;

#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
