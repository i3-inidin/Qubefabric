//! Cubes that run at certain times instead of always.
//!
//! Each due time begins one run, and never two at once: a time that comes while
//! the former run is still at work is made up for after it, once. What fails is
//! repeated only as often as the manifest allows.

use std::fs;
use std::io::ErrorKind;
use std::process::{Command, Stdio};

use qf_service::store;
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde::{Deserialize, Serialize};

use crate::cube::Cube;
use crate::record::{End, Phase, Record};
use crate::wanted;

const DAY: u64 = 24 * 60;
/// How far to look for the next time: every rule comes back within a week.
const AHEAD: u64 = 8 * DAY;
/// A failed run is repeated after so many seconds at the earliest.
const PAUSE: u64 = 10;
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const WHAT: &str = "schedule of the Cube";

/// When a Cube runs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    /// Every so many minutes, counted from midnight.
    #[serde(default)]
    pub every_minutes: Option<u32>,
    /// At these times of day, for example `03:00`, by the clock of the server.
    #[serde(default)]
    pub at: Vec<String>,
    /// Only on these days of the week, for example `mon`. Without any, on all.
    #[serde(default)]
    pub days: Vec<String>,
    /// How often a failed run is repeated.
    #[serde(default)]
    pub retries: u32,
}

impl Schedule {
    /// Refuses what makes no sense.
    pub(crate) fn check(&self) -> Result<(), String> {
        let text = match (self.every_minutes, self.at.as_slice()) {
            (Some(1..=1440), []) => "",
            (Some(_), []) => "schedule everyMinutes must be between 1 and 1440",
            (None, [_, ..]) => "",
            _ => "schedule needs either everyMinutes or at",
        };
        if !text.is_empty() {
            return Err(text.to_owned());
        }
        if self.at.iter().any(|time| minutes(time).is_none()) {
            return Err("a time of day in a schedule looks like this: 03:00".to_owned());
        }
        if !self.days.iter().all(|day| DAYS.contains(&day.as_str())) {
            return Err(format!("days in a schedule are {}", DAYS.join(", ")));
        }
        if self.retries > 100 {
            return Err("schedule retries must be between 0 and 100".to_owned());
        }
        Ok(())
    }

    /// For people.
    pub(crate) fn describe(&self) -> String {
        let times = match self.every_minutes {
            Some(1) => "every minute".to_owned(),
            Some(minutes) => format!("every {minutes} minutes"),
            None => format!("at {}", self.at.join(", ")),
        };
        let days = if self.days.is_empty() {
            String::new()
        } else {
            format!(" on {}", self.days.join(", "))
        };
        let again = match self.retries {
            0 => "a failed run is not repeated".to_owned(),
            1 => "a failed run is repeated once".to_owned(),
            count => format!("a failed run is repeated up to {count} times"),
        };
        format!("{times}{days}, by the clock of this server, {again}")
    }

    /// Whether a run begins in this minute, counted from 1970 at the place of
    /// the server.
    fn is_due(&self, minute: u64) -> bool {
        // 1 January 1970 was a Thursday.
        let day = usize::try_from((minute / DAY + 4) % 7).unwrap_or_default();
        if !(self.days.is_empty() || self.days.iter().any(|name| name == DAYS[day])) {
            return false;
        }
        let time = minute % DAY;
        match self.every_minutes {
            Some(every) => time.is_multiple_of(every.max(1).into()),
            None => self.at.iter().any(|at| minutes(at) == Some(time)),
        }
    }

    /// The first time after this minute.
    fn next(&self, minute: u64) -> Option<u64> {
        (minute + 1..=minute + AHEAD).find(|&minute| self.is_due(minute))
    }
}

/// Reads a time of day, as minutes since midnight.
fn minutes(text: &str) -> Option<u64> {
    let (hours, minutes) = text.split_once(':')?;
    let number = |text: &str, most: u64| {
        let digits = text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit());
        let number: u64 = text.parse().ok()?;
        (digits && number < most).then_some(number)
    };
    Some(number(hours, 24)? * 60 + number(minutes, 60)?)
}

/// The minute since 1970 at the place of this server. When the clocks go back, it
/// does as well, and nothing is due twice.
///
/// Only the system knows the rules for that.
pub(crate) fn local_minute() -> Result<u64, Failure> {
    let what = "cannot find out the time of day";
    let output = Command::new("/usr/bin/date")
        .arg("+%z")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .or_fail(ErrorCode::Unavailable, what)?;
    let text = String::from_utf8_lossy(&output.stdout);
    let offset = offset(text.trim());
    let offset = offset.ok_or_else(|| Failure::new(ErrorCode::Unavailable, what))?;
    Ok((now() / 60).saturating_add_signed(offset))
}

/// Minutes for `+0130`.
fn offset(text: &str) -> Option<i64> {
    let digits = text.get(1..)?;
    let hours: i64 = digits.get(..2)?.parse().ok()?;
    let minutes: i64 = digits.get(2..)?.parse().ok()?;
    let sign = if text.starts_with('-') { -1 } else { 1 };
    Some(sign * (hours * 60 + minutes))
}

/// How far the times of a Cube have been dealt with. It survives a restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Turn {
    /// All times up to this minute.
    done: u64,
    /// Number of the latest run before the one that is due. As long as it is the
    /// latest one, that one has not begun.
    before: Option<u64>,
    /// How often the latest one was repeated.
    tries: u32,
}

/// What has to happen to a Cube that does not run right now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Nothing until later.
    Rest,
    /// It is time. Until the run begins, every look says so.
    Begin,
}

/// Decides for a Cube whose latest run is over.
pub(crate) fn step(cube: &Cube, schedule: &Schedule, minute: u64) -> Result<Step, Failure> {
    let record = Record::load(cube)?;
    let latest = record.as_ref().map_or(0, |record| record.generation);
    let Some(turn) = load(cube)? else {
        // Its schedule begins now.
        let turn = Turn {
            done: minute,
            before: None,
            tries: 0,
        };
        return save(cube, turn).map(|()| Step::Rest);
    };
    let failed = record.as_ref().and_then(failed_at);
    let next = decide(turn, schedule, minute, latest, failed, now());
    if let Some(next) = next
        && next != turn
    {
        // Noted first. If the server fails now, the run is still due once.
        save(cube, next)?;
    }
    Ok(if next.is_some() {
        Step::Begin
    } else {
        Step::Rest
    })
}

/// The turn in which a run has to begin, if one has to.
fn decide(
    turn: Turn,
    schedule: &Schedule,
    minute: u64,
    latest: u64,
    failed: Option<u64>,
    now: u64,
) -> Option<Turn> {
    if turn.before == Some(latest) {
        return Some(turn);
    }
    let due = schedule.next(turn.done).is_some_and(|due| due <= minute);
    if due {
        return Some(Turn {
            done: minute,
            before: Some(latest),
            tries: 0,
        });
    }
    let again = failed.is_some_and(|at| now >= at + PAUSE) && turn.tries < schedule.retries;
    again.then_some(Turn {
        before: Some(latest),
        tries: turn.tries + 1,
        ..turn
    })
}

/// When the latest run has failed, if it has.
fn failed_at(record: &Record) -> Option<u64> {
    match &record.phase {
        Phase::Ended {
            end: End::Exit(0), ..
        } => None,
        Phase::Ended { ended_at, .. } => Some(*ended_at),
        // Nobody saw its end, for example because the server lost power.
        _ => Some(0),
    }
}

/// How a Cube with a schedule is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    /// The times, for people.
    pub times: String,
    /// When the next run begins, by the clock of the server.
    pub next: Option<String>,
    /// Whether the latest run has failed and is not repeated any more.
    pub failed: bool,
}

/// The plan of a Cube that is supposed to run at certain times.
#[must_use]
pub fn planned(cube: &Cube) -> Option<Planned> {
    let schedule = wanted::manifest(cube).ok()?.schedule?;
    let minute = local_minute().ok();
    let next = minute.and_then(|minute| schedule.next(minute));
    let record = Record::load(cube).ok().flatten();
    let over = record.filter(|record| matches!(record.phase, Phase::Ended { .. }));
    let tries = load(cube).ok().flatten().map_or(0, |turn| turn.tries);
    Some(Planned {
        times: schedule.describe(),
        // Without seconds.
        next: next.map(|minute| date(minute * 60)[..16].to_owned()),
        failed: over.as_ref().and_then(failed_at).is_some() && tries >= schedule.retries,
    })
}

/// A schedule begins anew with the next look.
pub(crate) fn forget(cube: &Cube) -> Result<(), Failure> {
    match fs::remove_file(cube.turn_file()) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).or_fail(ErrorCode::Unavailable, WHAT)
        }
        _ => Ok(()),
    }
}

fn load(cube: &Cube) -> Result<Option<Turn>, Failure> {
    match fs::read(cube.turn_file()) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            let turn = serde_json::from_slice(&data);
            turn.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
        }
    }
}

fn save(cube: &Cube, turn: Turn) -> Result<(), Failure> {
    let data = serde_json::to_vec(&turn).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&cube.turn_file(), &data).or_fail(ErrorCode::Unavailable, WHAT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Schedule, String> {
        let schedule: Schedule = serde_json::from_str(text).map_err(|error| error.to_string())?;
        schedule.check().map(|()| schedule)
    }

    /// Friday, 1 January 2027, midnight.
    const FRIDAY: u64 = 20_819 * DAY;

    #[test]
    fn a_schedule_has_times_or_a_pace() {
        for good in [
            r#"{ "everyMinutes": 15 }"#,
            r#"{ "at": ["03:00", "15:30"], "days": ["mon", "fri"], "retries": 2 }"#,
        ] {
            assert!(read(good).is_ok(), "{good}");
        }
        for bad in [
            "{}",
            r#"{ "everyMinutes": 0 }"#,
            r#"{ "everyMinutes": 15, "at": ["03:00"] }"#,
            r#"{ "at": ["3:00"] }"#,
            r#"{ "at": ["24:00"] }"#,
            r#"{ "at": ["03:00"], "days": ["monday"] }"#,
            r#"{ "at": ["03:00"], "retries": 101 }"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_next_time_is_found() {
        let daily = read(r#"{ "at": ["03:00"] }"#).unwrap();
        assert_eq!(daily.next(FRIDAY), Some(FRIDAY + 180));
        assert_eq!(daily.next(FRIDAY + 180), Some(FRIDAY + DAY + 180));
        let monday = read(r#"{ "at": ["03:00"], "days": ["mon"] }"#).unwrap();
        assert_eq!(monday.next(FRIDAY), Some(FRIDAY + 3 * DAY + 180));
        let often = read(r#"{ "everyMinutes": 15 }"#).unwrap();
        assert_eq!(often.next(FRIDAY + 1), Some(FRIDAY + 15));
    }

    #[test]
    fn each_time_begins_one_run() {
        let schedule = read(r#"{ "at": ["03:00"], "retries": 1 }"#).unwrap();
        let turn = Turn {
            done: FRIDAY,
            before: None,
            tries: 0,
        };
        let look = |turn, minute, latest, failed| {
            decide(turn, &schedule, FRIDAY + minute, latest, failed, 1000)
        };
        assert_eq!(look(turn, 179, 4, None), None);
        let due = look(turn, 180, 4, None).unwrap();
        // Until it has begun it stays due, and after that it is done.
        assert_eq!(look(due, 181, 4, None), Some(due));
        assert_eq!(look(due, 181, 5, None), None);
        // A failure is repeated once, but not at once.
        assert_eq!(look(due, 181, 5, Some(995)), None);
        let again = look(due, 181, 5, Some(990)).unwrap();
        assert_eq!((again.before, again.tries), (Some(5), 1));
        assert_eq!(look(again, 182, 6, Some(900)), None);
        // Times that were missed are made up for once.
        let late = look(turn, 3 * DAY, 4, None).unwrap();
        assert_eq!(late.done, FRIDAY + 3 * DAY);
        assert_eq!(look(late, 3 * DAY, 5, None), None);
    }

    #[test]
    fn the_place_of_the_server_counts() {
        assert_eq!(offset("+0200"), Some(120));
        assert_eq!(offset("-0330"), Some(-210));
        assert_eq!(offset(""), None);
    }
}
