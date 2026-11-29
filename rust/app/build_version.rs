//! Shared validation for the build script and its hosted contract tests.

pub const DEFAULT_VERSION: &str = "0.0.1";

pub fn validate(version: &str) -> Result<(), &'static str> {
    if version.is_empty() || version.len() > 128 || !version.is_ascii() {
        return Err(
            "CRON_PERSON_BUILD_VERSION must be an ASCII semantic version of at most 128 bytes",
        );
    }
    let (release, build) = version
        .split_once('+')
        .map_or((version, None), |(release, build)| (release, Some(build)));
    let (core, prerelease) = release
        .split_once('-')
        .map_or((release, None), |(core, suffix)| (core, Some(suffix)));
    let numbers: Vec<_> = core.split('.').collect();
    if numbers.len() != 3 || !numbers.iter().all(|number| numeric(number)) {
        return Err(
            "CRON_PERSON_BUILD_VERSION must have three numeric components without leading zeroes",
        );
    }
    for (suffix, strict_numeric) in [(prerelease, true), (build, false)] {
        if let Some(suffix) = suffix
            && !suffix.split('.').all(|identifier| {
                !identifier.is_empty()
                    && identifier
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    && (!strict_numeric
                        || !identifier.bytes().all(|byte| byte.is_ascii_digit())
                        || numeric(identifier))
            })
        {
            return Err("CRON_PERSON_BUILD_VERSION has invalid semantic-version identifiers");
        }
    }
    Ok(())
}

fn numeric(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value.len() == 1 || !value.starts_with('0'))
}
