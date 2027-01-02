//! Where backups go, and when they are made.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_backup::{Kept, Place};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail, now};
use qf_volume::all_go_on;
use serde::{Deserialize, Serialize};

use super::{JOB, scope};
use crate::{kms, root};

const WHAT: &str = "plan for backups";
const INTERVAL: Duration = Duration::from_secs(20);
/// After a failure the next attempt follows in so many seconds.
const AGAIN: u64 = 60 * 60;

/// What a person has decided.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Plan {
    /// Full path of the folder, best on another disk.
    pub(super) folder: PathBuf,
    /// Times of day, for example `02:30,14:30`, by the clock of the server.
    pub(super) time: String,
    /// How many of the latest are kept.
    pub(super) kept: usize,
    /// Of how many weeks the last one is kept as well.
    #[serde(default)]
    pub(super) weeks: usize,
    /// The same for months.
    #[serde(default)]
    pub(super) months: usize,
    /// When that was decided, in seconds since 1970.
    pub(super) since: u64,
}

/// How the latest backup went. In contrast to the note about the work it survives
/// a restart of the server.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Last {
    pub(super) begun: u64,
    pub(super) succeeded: Option<u64>,
    pub(super) failure: Option<String>,
}

pub(super) fn load() -> Result<Option<Plan>, Failure> {
    match fs::read(file("plan.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            let plan = serde_json::from_slice(&data);
            plan.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
        }
    }
}

pub(super) fn expect() -> Result<Plan, Failure> {
    load()?.ok_or_else(|| {
        let text = "nobody has decided yet where backups go: qf backup set <name>";
        Failure::new(ErrorCode::Conflict, text)
    })
}

pub(super) fn last() -> Last {
    let data = fs::read(file("last.json")).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

pub(super) fn note(last: &Last) -> Result<(), Failure> {
    keep_file("last.json", last)
}

impl Plan {
    /// Reads what a person wants: the times of day, and how many of the latest, of
    /// weeks and of months are kept.
    fn parse(folder: &str, rest: [&str; 4]) -> Result<Self, Failure> {
        let [time, kept, weeks, months] = rest;
        let folder = place(folder)?;
        let invalid = |text| Failure::new(ErrorCode::Invalid, text);
        let number = |text: &str, least: usize, most: usize| {
            let number = text.parse().ok();
            number.filter(|number| (least..=most).contains(number))
        };
        let kept = number(kept, 1, 366);
        let kept = kept.ok_or_else(|| invalid("between 1 and 366 backups can be kept"))?;
        let weeks = number(weeks, 0, 520).ok_or_else(|| invalid("at most 520 weeks"))?;
        let months = number(months, 0, 120).ok_or_else(|| invalid("at most 120 months"))?;
        if !time.split(',').all(is_time) || time.split(',').count() > 24 {
            let text = "a time of day looks like this: 02:30, several like this: 02:30,14:30";
            return Err(invalid(text));
        }
        Ok(Self {
            folder,
            time: time.to_owned(),
            kept,
            weeks,
            months,
            since: now(),
        })
    }

    pub(super) const fn kept(&self) -> Kept {
        Kept {
            latest: self.kept,
            weeks: self.weeks,
            months: self.months,
        }
    }

    /// Which ones are kept, for people.
    pub(super) fn describe_kept(&self) -> String {
        let mut text = format!("the latest {}", self.kept);
        for (count, what) in [(self.weeks, "weeks"), (self.months, "months")] {
            if count > 0 {
                text.push_str(&format!(", the last one of each of {count} {what}"));
            }
        }
        text
    }

    /// When they are made, for people.
    pub(super) fn describe_times(&self) -> String {
        self.time.replace(',', " and ")
    }
}

/// The folder of this name. The present one may stay where it is, wherever that is.
fn place(folder: &str) -> Result<PathBuf, Failure> {
    let present = load()?.map(|plan| plan.folder);
    match present.filter(|present| present == Path::new(folder)) {
        Some(present) => {
            Place::new(&present).check()?;
            Ok(present)
        }
        None => root::inside(folder),
    }
}

/// Whether this is a time of day like `02:30`.
pub fn is_time(text: &str) -> bool {
    let number = |text: &str, most: u32| {
        text.len() == 2
            && text.bytes().all(|byte| byte.is_ascii_digit())
            && text.parse().is_ok_and(|number: u32| number < most)
    };
    let parts = text.split_once(':');
    parts.is_some_and(|(hours, minutes)| number(hours, 24) && number(minutes, 60))
}

/// Says what the plan means.
pub(super) fn preview(folder: &str, rest: [&str; 4]) -> Result<String, Failure> {
    let plan = Plan::parse(folder, rest)?;
    let before = load()?.map_or_else(String::new, |before| {
        format!(
            "\nBefore    in {} at {}. What is there stays there",
            before.folder.display(),
            before.describe_times()
        )
    });
    let mut text = format!(
        "Back up   all Cubes with their volumes and the settings of this server\n\
         Into      {}/qubefabric{}\n\
         When      every day at {}\n\
         Kept      {} of this server{before}\n\
         Effect    Cubes keep running. A program that writes to its volume waits\n\
         \u{20}         meanwhile, about a second for every GiB in it",
        plan.folder.display(),
        root::note_new(&plan.folder),
        plan.describe_times(),
        plan.describe_kept()
    );
    let (without, settings) = scope::exceptions()?;
    if !settings.is_empty() {
        let names = settings.join(", ");
        text.push_str(&format!(
            "\nOnly      the settings of {names}, without volumes"
        ));
    }
    if !without.is_empty() {
        text.push_str(&format!("\nNot       {}", without.join(", ")));
    }
    text.push_str(if kms::current()?.is_some() {
        "\nEncrypted volumes, secrets and private keys, with a key in the KMS. The rest of\n\
         \u{20}         the settings and the images can be read by whoever has the folder"
    } else {
        "\nMissing   secrets and private keys of websites. This server is not connected to a\n\
         \u{20}         KMS, so they could not be encrypted"
    });
    if root::is_on_own_disk(&plan.folder) {
        text.push_str(
            "\nWARNING   this is the disk of the server itself. If it fails, the backups are\n\
             \u{20}         lost as well",
        );
    }
    Ok(text)
}

/// Makes backups according to this plan from now on.
pub(super) fn set(folder: &str, rest: [&str; 4]) -> Result<String, Failure> {
    let plan = Plan::parse(folder, rest)?;
    root::create(&plan.folder)?;
    Place::new(&plan.folder).prepare()?;
    keep_file("plan.json", &plan)?;
    Ok(format!(
        "a backup is made every day at {}",
        plan.describe_times()
    ))
}

/// Where backups go, if somebody has decided that.
pub fn folder() -> Result<Option<PathBuf>, Failure> {
    Ok(load()?.map(|plan| plan.folder))
}

/// Lets them go to another folder from now on. Everything else stays as it is.
pub fn go_to(folder: PathBuf) -> Result<(), Failure> {
    let plan = Plan {
        folder,
        ..expect()?
    };
    root::create(&plan.folder)?;
    Place::new(&plan.folder).prepare()?;
    keep_file("plan.json", &plan)
}

pub(super) fn preview_off() -> Result<String, Failure> {
    let plan = expect()?;
    Ok(format!(
        "End       the daily backup\n\
         Effect    the backups in {} stay there. No new ones are made",
        plan.folder.display()
    ))
}

pub(super) fn off() -> Result<String, Failure> {
    expect()?;
    fs::remove_file(file("plan.json")).or_fail(ErrorCode::Unavailable, WHAT)?;
    // Whatever went wrong does not matter any more.
    let _ = fs::remove_file(file("last.json"));
    Ok("no more backups are made".to_owned())
}

pub(super) fn preview_now() -> Result<String, Failure> {
    let plan = expect()?;
    Place::new(&plan.folder).check()?;
    Ok(format!(
        "Back up   all Cubes with their volumes and the settings of this server, now\n\
         Into      {}\n\
         Effect    Cubes keep running. A program that writes to its volume waits meanwhile",
        plan.folder.display()
    ))
}

/// Begins a backup whenever it is time, for ever.
pub fn keep() {
    loop {
        if !JOB.is_running() {
            // If one was interrupted, nobody else lets the volumes go on.
            let _ = all_go_on();
            if is_due().unwrap_or(false) {
                // Noted there if it fails.
                let _ = JOB.begin(&["backup-work"], &[]);
            }
        }
        sleep(INTERVAL);
    }
}

fn is_due() -> Result<bool, Failure> {
    let Some(plan) = load()? else {
        return Ok(false);
    };
    let last = last();
    if last.failure.is_some() && now() > last.begun + AGAIN {
        return Ok(true);
    }
    for time in plan.time.split(',') {
        let moment = today_at(time)?;
        if moment <= now() && last.begun.max(plan.since) < moment {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The time of day at the place of this server. Only the system knows the rules
/// for that.
pub fn today_at(time: &str) -> Result<u64, Failure> {
    let what = "cannot find out the time of day";
    let output = Command::new("/usr/bin/date")
        .arg(format!("--date=today {time}"))
        .arg("+%s")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .or_fail(ErrorCode::Unavailable, what)?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim().parse().or_fail(ErrorCode::Unavailable, what)
}

pub(super) fn keep_file(name: &str, content: &impl Serialize) -> Result<(), Failure> {
    let data = serde_json::to_vec(content).or_fail(ErrorCode::Invalid, WHAT)?;
    let mut folder = DirBuilder::new();
    let created = folder.recursive(true).mode(0o700).create(file(""));
    created
        .and_then(|()| store(&file(name), &data))
        .or_fail(ErrorCode::Unavailable, WHAT)
}

pub(super) fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("backup").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_day_is_recognized() {
        for time in ["00:00", "02:30", "23:59"] {
            assert!(is_time(time), "{time}");
        }
        for time in ["", "2:30", "24:00", "12:60", "+1:00", "12:00:00", "noon"] {
            assert!(!is_time(time), "{time}");
        }
    }
}
