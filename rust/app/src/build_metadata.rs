//! Private linked identity for offline release verification, not a CLI format.

// `used` alone does not retain a symbol in the final linked executable. The
// startup reference additionally crosses an optimization barrier; release/LTO
// qualification verifies the final file and fails if this record disappears.
#[used]
static IDENTITY: &str = concat!(
    "\0cron-person-native-build-v1\0",
    env!("CRON_PERSON_BUILD_VERSION"),
    "\0",
    env!("CRON_PERSON_BUILD_TARGET"),
    "\0end-cron-person-native-build\0",
);

pub fn retain() {
    let _ = std::hint::black_box(IDENTITY);
}
