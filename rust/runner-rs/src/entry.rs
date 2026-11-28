//! Native execution. Disable default features to omit every bridge symbol.
#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
mod process;
pub mod runner;
#[cfg(windows)]
mod windows_shell;
#[cfg(feature = "bridge")]
pub use bridge::*;
