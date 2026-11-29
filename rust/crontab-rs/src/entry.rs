//! Independent native crontab text and process behavior.
#[cfg(unix)]
mod exec;
pub mod native;
#[cfg(windows)]
mod windows;

#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
