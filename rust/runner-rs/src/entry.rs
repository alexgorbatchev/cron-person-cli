//! Native execution. Disable default features to omit every bridge symbol.

mod process;
pub mod runner;
#[cfg(windows)]
mod windows_shell;
