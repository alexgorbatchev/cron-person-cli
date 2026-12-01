//! Isolate generated FFI exports while keeping the native port available to Rust consumers.

#[cfg(unix)]
mod platform;

pub mod port;
