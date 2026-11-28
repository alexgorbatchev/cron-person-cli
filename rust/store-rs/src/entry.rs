//! Native authorization persistence, inspection and scheduling. See the unit
//! ledger for approved data-format differences and platform acceptance limits.
pub mod store;

#[cfg(feature = "bridge")]
#[path = "lib.rs"]
mod bridge;
#[cfg(feature = "bridge")]
pub use bridge::*;
