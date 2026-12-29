//! Time that nobody can set back.

use std::fs;

use qf_types::{ErrorCode, Failure, OrFail};

/// Identifies the current start of the server.
///
/// # Errors
///
/// Fails if the kernel does not say.
pub fn boot() -> Result<String, Failure> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|text| text.trim().to_owned())
        .or_fail(ErrorCode::Unavailable, "cannot identify server start")
}

/// Seconds since the server started. Together with [`boot`] this is a time
/// that does not depend on the clock and its settings.
///
/// # Errors
///
/// Fails if the kernel does not say.
pub fn uptime() -> Result<u64, Failure> {
    let what = "cannot read the time since the server started";
    let text = fs::read_to_string("/proc/uptime").or_fail(ErrorCode::Unavailable, what)?;
    let seconds = text.split(['.', ' ']).next().unwrap_or_default();
    seconds.parse().or_fail(ErrorCode::Unavailable, what)
}
