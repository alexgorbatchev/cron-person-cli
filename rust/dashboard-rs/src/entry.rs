//! Embedded dashboard HTTP runtime, independent of the migration bridge.

mod assets;
pub mod dashboard;
mod document;

#[cfg(test)]
#[path = "../tests/support/recorded.rs"]
mod recorded;
