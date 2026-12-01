//! Independent native crontab text and process behavior.
#[cfg(unix)]
mod exec;
pub mod native;
#[cfg(windows)]
mod windows;
