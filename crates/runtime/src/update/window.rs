//! When updates may begin.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use qf_service::store;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use super::job::folder;

const WHAT: &str = "maintenance window";
const DAY: u32 = 24 * 60;

/// A time of every day at which updates may begin.
///
/// It says nothing about their end: what has begun is brought to an end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Window {
    /// Minutes since midnight.
    from: u32,
    /// The same. An earlier time than the beginning means the next day.
    to: u32,
    /// Whether a person decides at the end what happens to updates that still
    /// wait. Otherwise they simply continue.
    pub ask: bool,
}

impl Window {
    /// Reads `22:00-04:00`.
    ///
    /// # Errors
    ///
    /// `Invalid` for anything else.
    pub fn parse(text: &str, ask: bool) -> Result<Self, Failure> {
        let times = text.split_once('-');
        let times = times.and_then(|(from, to)| Some((minutes(from)?, minutes(to)?)));
        let (from, to) = times.filter(|(from, to)| from != to).ok_or_else(|| {
            let text = "a maintenance window looks like this: 22:00-04:00";
            Failure::new(ErrorCode::Invalid, text)
        })?;
        Ok(Self { from, to, ask })
    }

    /// Whether this time of day lies in it.
    fn contains(self, now: u32) -> bool {
        let since = |time: u32| (time + DAY - self.from) % DAY;
        since(now) < since(self.to)
    }

    /// Whether updates may begin now.
    pub(super) fn is_open(self) -> Result<bool, Failure> {
        Ok(self.contains(now()?))
    }
}

impl fmt::Display for Window {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { from, to, .. } = self;
        let (h, m) = (from / 60, from % 60);
        write!(f, "{h:02}:{m:02}-{:02}:{:02}", to / 60, to % 60)
    }
}

/// The window of this server, if there is one.
///
/// # Errors
///
/// Fails if that cannot be found out.
pub fn window() -> Result<Option<Window>, Failure> {
    match fs::read(file()) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            let window = serde_json::from_slice(&data);
            window.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
        }
    }
}

/// Updates only begin in this window from now on.
///
/// # Errors
///
/// Fails if it cannot be stored.
pub fn set(window: &Window) -> Result<(), Failure> {
    let data = serde_json::to_vec(window).or_fail(ErrorCode::Invalid, WHAT)?;
    folder()?;
    store(&file(), &data).or_fail(ErrorCode::Unavailable, WHAT)
}

/// Updates may begin at any time from now on.
///
/// # Errors
///
/// Fails if the window cannot be removed.
pub fn clear() -> Result<(), Failure> {
    match fs::remove_file(file()) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).or_fail(ErrorCode::Unavailable, WHAT)
        }
        _ => Ok(()),
    }
}

fn file() -> PathBuf {
    super::job::place().join("window")
}

fn minutes(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    let number = |text: &str, most: u32| {
        let digits = text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit());
        let number: u32 = text.parse().ok()?;
        (digits && number < most).then_some(number)
    };
    Some(number(hours, 24)? * 60 + number(minutes, 60)?)
}

/// The time of day at the place of this server. Only the system knows the rules
/// for that.
fn now() -> Result<u32, Failure> {
    let what = "cannot find out the time of day";
    let output = Command::new("/usr/bin/date")
        .arg("+%H:%M")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .or_fail(ErrorCode::Unavailable, what)?;
    let text = String::from_utf8_lossy(&output.stdout);
    minutes(text.trim()).ok_or_else(|| Failure::new(ErrorCode::Unavailable, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_can_pass_midnight() {
        let night = Window::parse("22:00-04:30", false).unwrap();
        assert_eq!(night.to_string(), "22:00-04:30");
        for (time, inside) in [
            ("21:59", false),
            ("22:00", true),
            ("00:00", true),
            ("04:29", true),
            ("04:30", false),
            ("12:00", false),
        ] {
            assert_eq!(night.contains(minutes(time).unwrap()), inside, "{time}");
        }
        let day = Window::parse("09:00-17:00", true).unwrap();
        assert!(day.contains(12 * 60) && !day.contains(18 * 60));
    }

    #[test]
    fn anything_else_is_no_window() {
        for text in [
            "",
            "22:00",
            "22-04",
            "24:00-01:00",
            "1:00-2:00",
            "10:00-10:00",
        ] {
            assert!(Window::parse(text, false).is_err(), "{text}");
        }
    }
}
