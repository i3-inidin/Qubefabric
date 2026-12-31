//! What the gateway to the internet may use, and what it uses.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::gateway::{gateway_process, has_gateway, kill_gateway, latest_gateway};
use crate::group::{self, EndpointGroup};
use crate::status::Consumed;

const WHAT: &str = "limits of the gateway";
/// Fewer would not do for a few hundred connections.
const LEAST_MEMORY: u64 = 256;
const MOST_MEMORY: u64 = 64 * 1024;
const LEAST_PROCESSOR: u64 = 50;
const MOST_PROCESSOR: u64 = 6400;
/// How long another gateway may take to be there.
const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

/// The limits that a person can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Allowance {
    /// Memory in MiB.
    pub memory_mib: u64,
    /// Processor time, 100 is one core. Without it there is no limit.
    pub cpu_percent: Option<u64>,
}

impl Default for Allowance {
    fn default() -> Self {
        Self {
            memory_mib: 1024,
            cpu_percent: None,
        }
    }
}

impl Allowance {
    /// Reads both numbers. `none` stands for no limit of the processor.
    ///
    /// # Errors
    ///
    /// `Invalid` with the permitted range.
    pub fn parse(memory: &str, processor: &str) -> Result<Self, Failure> {
        let number = |text: &str, least: u64, most: u64, what: &str| {
            let number = text.parse().ok();
            let number = number.filter(|number| (least..=most).contains(number));
            number.ok_or_else(|| {
                let text = format!("{what} must be a number between {least} and {most}");
                Failure::new(ErrorCode::Invalid, text)
            })
        };
        let cpu_percent = match processor {
            "none" => None,
            percent => {
                let what = "the processor in percent";
                Some(number(percent, LEAST_PROCESSOR, MOST_PROCESSOR, what)?)
            }
        };
        Ok(Self {
            memory_mib: number(memory, LEAST_MEMORY, MOST_MEMORY, "the memory in MiB")?,
            cpu_percent,
        })
    }

    /// The present ones. Without a decision, or if it cannot be read, the usual ones.
    #[must_use]
    pub fn present() -> Self {
        let data = fs::read(file()).unwrap_or_default();
        serde_json::from_slice(&data).unwrap_or_default()
    }

    /// Uses these from now on, also for the gateway that is running.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be stored or do not take effect.
    pub fn apply(self) -> Result<(), Failure> {
        let data = serde_json::to_vec(&self).or_fail(ErrorCode::Invalid, WHAT)?;
        store(&file(), &data).or_fail(ErrorCode::Unavailable, WHAT)?;
        if has_gateway() {
            EndpointGroup::of(Id::internet().as_str()).limit(&self.files())?;
        }
        Ok(())
    }

    /// The same in the notation of the kernel.
    pub(crate) fn files(self) -> [(&'static str, String); 2] {
        let time = self.cpu_percent.map_or_else(
            || "max 100000".to_owned(),
            |percent| format!("{} 100000", percent * 1000),
        );
        let memory = self.memory_mib * 1024 * 1024;
        [("memory.max", memory.to_string()), ("cpu.max", time)]
    }
}

/// What the gateway uses, or nothing if there is none.
#[must_use]
pub fn gateway_use() -> Option<Consumed> {
    let (number, _) = latest_gateway().filter(|_| has_gateway())?;
    let name = Id::internet();
    let group = format!("{name}-endpoint");
    Some(Consumed {
        instance: format!("{name}-{number}"),
        microseconds: group::processor(&group)?,
        memory_mib: group::memory(&group)?,
    })
}

/// For how many seconds the present gateway has been there.
#[must_use]
pub fn gateway_age() -> Option<u64> {
    let (_, begun) = latest_gateway().filter(|_| has_gateway())?;
    Some(begun.elapsed().ok()?.as_secs())
}

/// Replaces the gateway by a new one. All its connections end.
///
/// # Errors
///
/// Fails if there is none, or if no other one takes over in time.
pub fn restart_gateway() -> Result<(), Failure> {
    let Some(before) = gateway_process() else {
        let text = "the gateway is not running, and starts by itself as soon as it can";
        return Err(Failure::new(ErrorCode::Conflict, text));
    };
    kill_gateway()?;
    let deadline = Instant::now() + PATIENCE;
    while gateway_process().is_none_or(|now| now == before) {
        if Instant::now() > deadline {
            let text = "the gateway has ended, but no other one has taken over yet";
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
        std::thread::sleep(PAUSE);
    }
    Ok(())
}

fn file() -> PathBuf {
    Path::new(DATA).join("gateway/limits.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_have_a_sensible_range() {
        let limits = Allowance::parse("512", "150").unwrap();
        assert_eq!(limits.files()[0].1, "536870912");
        assert_eq!(limits.files()[1].1, "150000 100000");
        let free = Allowance::parse("1024", "none").unwrap();
        assert_eq!(free, Allowance::default());
        assert_eq!(free.files()[1].1, "max 100000");
        for (memory, processor) in [("16", "none"), ("512", "5"), ("much", "100"), ("512", "")] {
            assert!(Allowance::parse(memory, processor).is_err());
        }
    }
}
