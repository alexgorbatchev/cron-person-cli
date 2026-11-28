//! Bootstrap implementation; generated FFI and fixture support are optional.
pub mod bootstrap;
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(unix)]
mod exec;
mod quote;
#[cfg(windows)]
mod windows;
#[cfg(feature = "bridge")]
pub use bridge::*;
