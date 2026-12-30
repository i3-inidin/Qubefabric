//! Watches over the disk with the logs.
//!
//! Without logs nobody can find out later what has happened. So if they cannot
//! be written, the server stops all Cubes in an orderly way. Long before that it
//! warns, and says how much time is left.

use std::fs;
use std::path::{Path, PathBuf};

use qf_service::{DATA, RUN, store};
use qf_types::{ErrorCode, Failure, OrFail};
use qf_volume::allocated;
use rustix::fs::statvfs;
use serde::{Deserialize, Serialize};

/// The logs as this module needs them.
pub trait Logs: Send + Sync {
    /// Where they lie at the moment.
    ///
    /// # Errors
    ///
    /// Fails if that is unknown.
    fn folder(&self) -> Result<PathBuf, Failure>;

    /// Tries to write to their disk.
    ///
    /// # Errors
    ///
    /// Fails if that is not possible.
    fn probe(&self) -> Result<(), Failure>;

    /// Records that the server itself did something.
    fn record(&self, action: &str, detail: &str);

    /// Records how something ended that a person had ordered earlier.
    fn changed(&self, action: &str, target: &str, success: bool, detail: &str);
}

const MIB: u64 = 1024 * 1024;
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// If less is free, all Cubes stop. That is enough to finish everything and to
/// move the logs.
pub(crate) const RESERVE: u64 = 64 * MIB;
/// If less is free, there is no time to lose.
const LITTLE: u64 = 512 * MIB;
/// How long samples are kept.
const MEMORY: u64 = 14 * DAY;

/// How much there is to worry about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Nothing.
    Fine,
    /// Something should be done within the next days.
    Early,
    /// Something must be done now.
    Urgent,
    /// All Cubes stop.
    Full,
}

impl Level {
    /// Short name for programs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fine => "fine",
            Self::Early => "early",
            Self::Urgent => "urgent",
            Self::Full => "full",
        }
    }
}

/// The room on the disk with the logs.
#[derive(Debug, Clone)]
pub struct Room {
    /// Folder with the logs.
    pub folder: PathBuf,
    /// Free bytes.
    pub free: u64,
    /// All bytes.
    pub total: u64,
    /// How long it will last at the present pace, in hours. `None` if nothing is
    /// being used up, or if it is too early to tell.
    pub hours: Option<u64>,
    /// Free bytes if there were no volumes. Creating one is not a sign that the
    /// logs grow. `None` if that is unknown.
    pub(crate) settled: Option<u64>,
}

/// How much was free in the past.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Samples {
    folder: PathBuf,
    /// Seconds since 1970 and free bytes without volumes, oldest first.
    free: Vec<(u64, u64)>,
}

impl Room {
    /// Looks at the disk now.
    ///
    /// # Errors
    ///
    /// Fails if the folder is not there.
    pub fn of(logs: &dyn Logs, now: u64) -> Result<Self, Failure> {
        let folder = logs.folder()?;
        let (free, total) = space(&folder)?;
        let settled = allocated(&folder).map(|bytes| free + bytes);
        let hours = settled.and_then(|settled| Samples::load(&folder).hours(now, free, settled));
        Ok(Self {
            folder,
            free,
            total,
            hours,
            settled,
        })
    }

    /// How much there is to worry about.
    #[must_use]
    pub fn level(&self) -> Level {
        let within = |hours| self.hours.is_some_and(|left| left < hours);
        if self.free < RESERVE {
            Level::Full
        } else if self.free < LITTLE || within(24) {
            Level::Urgent
        } else if self.free < self.total / 10 || within(14 * 24) {
            Level::Early
        } else {
            Level::Fine
        }
    }

    /// For people.
    #[must_use]
    pub fn describe(&self) -> String {
        let pace = match self.hours {
            None => String::new(),
            Some(hours) if hours < 48 => {
                format!(", enough for about {hours} h at the present pace")
            }
            Some(hours) => format!(", enough for about {} days at the present pace", hours / 24),
        };
        format!(
            "{} MiB of {} MiB are free{pace}",
            self.free / MIB,
            self.total / MIB
        )
    }
}

/// So much must be free on the disk with the logs, so that Cubes may run again.
pub const ENOUGH: u64 = 2 * RESERVE;

/// Free and total bytes of the disk with this folder.
///
/// # Errors
///
/// Fails if it is not there.
pub fn space(folder: &Path) -> Result<(u64, u64), Failure> {
    let what = format!("cannot look at the disk with {}", folder.display());
    let disk = statvfs(folder).or_fail(ErrorCode::Unavailable, &what)?;
    Ok((disk.f_bavail * disk.f_frsize, disk.f_blocks * disk.f_frsize))
}

impl Samples {
    fn file() -> PathBuf {
        Path::new(DATA).join("room.json")
    }

    /// Samples of another disk say nothing about this one.
    pub(crate) fn load(folder: &Path) -> Self {
        let stored = fs::read(Self::file()).ok();
        stored
            .and_then(|data| serde_json::from_slice::<Self>(&data).ok())
            .filter(|samples| samples.folder == folder)
            .unwrap_or_else(|| Self {
                folder: folder.to_owned(),
                free: Vec::new(),
            })
    }

    /// Remembers one value per hour. Only an estimate depends on it, so a
    /// failure changes nothing.
    pub(crate) fn add(&mut self, now: u64, free: u64) {
        let recent = |&(at, _): &(u64, u64)| now.saturating_sub(at) < HOUR;
        if self.free.last().is_some_and(recent) {
            return;
        }
        self.free.push((now, free));
        self.free
            .retain(|&(at, _)| now.saturating_sub(at) <= MEMORY);
        if let Ok(data) = serde_json::to_vec(self) {
            let _ = store(&Self::file(), &data);
        }
    }

    /// The pace of the last day and that of the last two weeks: the faster one
    /// counts.
    fn hours(&self, now: u64, free: u64, settled: u64) -> Option<u64> {
        let left = free.saturating_sub(RESERVE);
        let estimate = |window: u64| {
            let within = |&&(at, _): &&(u64, u64)| now.saturating_sub(at) <= window;
            let &(at, before) = self.free.iter().find(within)?;
            let (age, used) = (now.saturating_sub(at), before.saturating_sub(settled));
            if age < HOUR || used == 0 {
                return None;
            }
            let seconds = u128::from(left) * u128::from(age) / u128::from(used);
            u64::try_from(seconds).ok().map(|seconds| seconds / HOUR)
        };
        [DAY, MEMORY].into_iter().filter_map(estimate).min()
    }
}

fn halted_file() -> PathBuf {
    Path::new(RUN).join("halted")
}

/// Why all Cubes are stopped, if they are.
#[must_use]
pub fn halted() -> Option<String> {
    let text = fs::read_to_string(halted_file());
    match text {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        // It exists. That is what counts.
        text => Some(text.unwrap_or_default()),
    }
}

pub(crate) fn set_halted(reason: Option<&str>) -> std::io::Result<()> {
    match reason {
        Some(reason) => fs::write(halted_file(), reason),
        None => fs::remove_file(halted_file()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(free: &[(u64, u64)]) -> Samples {
        Samples {
            folder: PathBuf::new(),
            free: free.to_vec(),
        }
    }

    #[test]
    fn the_faster_pace_counts() {
        let now = 14 * DAY;
        // 1 MiB per hour lately, much less before.
        let free = RESERVE + 100 * MIB;
        let both = samples(&[(0, free + 30 * MIB), (now - DAY, free + 24 * MIB)]);
        assert_eq!(both.hours(now, free, free), Some(100));
        let recent = samples(&[(now - 60, free + MIB)]);
        assert_eq!(recent.hours(now, free, free), None);
        assert_eq!(samples(&[(0, free)]).hours(now, free, free), None);
        assert_eq!(samples(&[]).hours(now, free, free), None);
        assert_eq!(both.hours(now, RESERVE, RESERVE), Some(0));
    }

    #[test]
    fn a_new_volume_is_no_growth() {
        let (now, volume) = (DAY, 1000 * MIB);
        let before = 2000 * MIB;
        let earlier = samples(&[(0, before)]);
        let free = before - volume;
        assert_eq!(earlier.hours(now, free, free + volume), None);
        // Without the volume in mind, this would look like the end.
        assert_eq!(earlier.hours(now, free, free), Some(22));
    }

    #[test]
    fn the_warning_comes_in_steps() {
        let level = |free: u64, hours| {
            let room = Room {
                folder: PathBuf::new(),
                free: free * MIB,
                total: 100_000 * MIB,
                hours,
                settled: None,
            };
            room.level()
        };
        assert_eq!(level(50_000, None), Level::Fine);
        assert_eq!(level(50_000, Some(1000)), Level::Fine);
        assert_eq!(level(50_000, Some(300)), Level::Early);
        assert_eq!(level(9_000, None), Level::Early);
        assert_eq!(level(50_000, Some(5)), Level::Urgent);
        assert_eq!(level(500, None), Level::Urgent);
        assert_eq!(level(63, None), Level::Full);
    }
}
