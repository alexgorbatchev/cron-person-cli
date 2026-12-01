//! Persistent replay of the frozen CLI corpus using the actual Cargo-built binary.

#![cfg(unix)]

#[path = "support/fixture.rs"]
mod fixture;
#[path = "support/replay.rs"]
mod replay;

#[test]
fn frozen_cli_cases() -> replay::Result<()> {
    replay::run(std::path::Path::new(env!("CARGO_BIN_EXE_cron-person")))
}

// Reexecuted by the supervisor with one owned request; ordinary test discovery is a no-op.
#[test]
fn fixture_replay_child() -> replay::Result<()> {
    replay::child(std::path::Path::new(env!("CARGO_BIN_EXE_cron-person")))
}
