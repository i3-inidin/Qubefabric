//! Cuts a Cube off when something is wrong with it, in three grades.
//!
//! The decision lies with the Cube on the disk. So it also applies to its next run
//! and after a restart of the server, until a person takes it back.

use std::fs;
use std::io::ErrorKind;
use std::str::FromStr;

use qf_flow::Bar;
use qf_service::store;
use qf_types::{ErrorCode, Failure, Id, OrFail, date, now, printable};
use serde::{Deserialize, Serialize};

use crate::cube::Cube;
use crate::door::{callers, describe};
use crate::group::freeze;
use crate::record::Record;
use crate::refresh::{Refreshed, refresh};
use crate::status::{Observed, observe};
use crate::update;

const WHAT: &str = "cannot cut the Cube off";
/// Longest reason, in characters.
const REASON: usize = 500;

/// How far it goes. Each grade includes the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Measure {
    /// It opens and accepts no new connections. Who is connected may finish.
    Limit,
    /// All connections end as well. Its program runs on.
    Separate,
    /// Its program is frozen with everything in its memory.
    Isolate,
}

/// That a Cube is cut off, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Quarantine {
    /// How far.
    pub measure: Measure,
    /// Why.
    pub reason: String,
    /// The account of the person, or the server itself.
    pub by: String,
    /// Since when.
    pub since: u64,
}

impl FromStr for Measure {
    type Err = Failure;

    fn from_str(text: &str) -> Result<Self, Failure> {
        match text {
            "limit" => Ok(Self::Limit),
            "separate" => Ok(Self::Separate),
            "isolate" => Ok(Self::Isolate),
            _ => {
                let text = "please choose one of: limit, separate, isolate";
                Err(Failure::new(ErrorCode::Invalid, text))
            }
        }
    }
}

impl Measure {
    const fn word(self) -> &'static str {
        match self {
            Self::Limit => "limited",
            Self::Separate => "separated",
            Self::Isolate => "isolated",
        }
    }

    const fn effect(self) -> &'static str {
        match self {
            Self::Limit => {
                "it opens and accepts no new connections. Who is connected may finish. \
                 Its program runs on"
            }
            Self::Separate => {
                "all its connections end, and it gets no new ones. Its program runs on"
            }
            Self::Isolate => {
                "all its connections end, and its program is frozen with everything in its \
                 memory. It neither starts nor is updated until somebody releases it"
            }
        }
    }
}

impl std::fmt::Display for Quarantine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (word, since) = (self.measure.word(), date(self.since));
        write!(
            f,
            "{word} since {since} UTC by {}: {}",
            self.by, self.reason
        )
    }
}

/// Whether a Cube is cut off.
///
/// # Errors
///
/// Fails if that is not certain. It then counts as cut off.
pub fn quarantine(cube: &Cube) -> Result<Option<Quarantine>, Failure> {
    let what = "it is unclear whether this Cube is cut off";
    match fs::read(cube.quarantine_file()) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::UnknownOutcome, what)?;
            let quarantine = serde_json::from_slice(&data);
            quarantine
                .or_fail(ErrorCode::UnknownOutcome, what)
                .map(Some)
        }
    }
}

/// What that means for the connections of a service.
pub(crate) fn bar(service: &Id) -> Bar {
    match quarantine(&Cube::new(service.clone())) {
        Ok(None) => Bar::None,
        Ok(Some(quarantine)) if quarantine.measure == Measure::Limit => Bar::New,
        Ok(Some(_)) | Err(_) => Bar::All,
    }
}

pub(crate) fn is_isolated(cube: &Cube) -> bool {
    match quarantine(cube) {
        Ok(None) => false,
        Ok(Some(quarantine)) => quarantine.measure == Measure::Isolate,
        Err(_) => true,
    }
}

/// An isolated Cube stays as it is, as evidence.
pub(crate) fn refuse_isolated(cube: &Cube) -> Result<(), Failure> {
    if !is_isolated(cube) {
        return Ok(());
    }
    let name = cube.name();
    let text = format!("cube {name} is isolated. To take that back: qf cube release {name}");
    Err(Failure::new(ErrorCode::Conflict, text))
}

fn check(cube: &Cube, measure: Measure) -> Result<(), Failure> {
    if !cube.exists() {
        let text = format!("there is no cube {}", cube.name());
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    match quarantine(cube) {
        Ok(Some(present)) if present.measure == measure => {
            let text = format!("cube {} is {present}", cube.name());
            Err(Failure::new(ErrorCode::Conflict, text))
        }
        _ => Ok(()),
    }
}

/// Describes cutting a Cube off.
///
/// # Errors
///
/// Fails if there is no such Cube, or if exactly that applies already.
pub fn preview_confine(cube: &Cube, measure: Measure, reason: &str) -> Result<String, Failure> {
    check(cube, measure)?;
    let name = cube.name();
    let mut text = format!(
        "Cube      {name} is {}\nEffect    {}",
        measure.word(),
        measure.effect()
    );
    if let Ok(present) = callers(name)
        && !present.is_empty()
    {
        text = format!("{text}\nConnected {}", describe(&present));
    }
    if let Ok(Some(present)) = quarantine(cube) {
        text = format!("{text}\nSo far    {present}");
    }
    let end = format!("until somebody takes it back: qf cube release {name}");
    Ok(format!(
        "{text}\nReason    {}\nLasts     {end}",
        tidy(reason)
    ))
}

/// Cuts a Cube off. `by` is a person or a part of the server.
///
/// # Errors
///
/// `UnknownOutcome` if it is not certain that it has taken effect everywhere. It
/// applies all the same, at the latest with the next renewal of its permissions.
pub fn confine(cube: &Cube, measure: Measure, by: &str, reason: &str) -> Result<String, Failure> {
    check(cube, measure)?;
    let former = quarantine(cube).ok().flatten();
    let quarantine = Quarantine {
        measure,
        reason: tidy(reason),
        by: by.to_owned(),
        since: now(),
    };
    let data = serde_json::to_vec(&quarantine).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&cube.quarantine_file(), &data).or_fail(ErrorCode::Unavailable, WHAT)?;
    let name = cube.name();
    // The freezing does not wait for anything that may fail.
    let frozen = set_frozen(cube, measure == Measure::Isolate);
    if measure == Measure::Isolate {
        // Its update would bring another program in place of the evidence.
        update::abandon(name)?;
    }
    let told = refresh(name);
    frozen?;
    let ended = match told? {
        Some(Refreshed::InForce { ended, .. }) => format!("{ended} connections were ended"),
        Some(Refreshed::AllEnded(_)) => "all connections were ended".to_owned(),
        Some(Refreshed::Unclear(reason)) => {
            return Err(Failure::new(ErrorCode::UnknownOutcome, reason));
        }
        None => "it had no connections".to_owned(),
    };
    let was = former.map_or_else(String::new, |former| {
        format!(", it was {} before", former.measure.word())
    });
    Ok(format!("cube {name} is {}{was}. {ended}", measure.word()))
}

/// Describes taking it back.
///
/// # Errors
///
/// Fails if the Cube is not cut off.
pub fn preview_release(cube: &Cube) -> Result<String, Failure> {
    let name = cube.name();
    let present = match quarantine(cube) {
        Ok(None) => {
            let text = format!("cube {name} is not cut off");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        Ok(Some(present)) => present.to_string(),
        Err(failure) => failure.to_string(),
    };
    let frozen = match is_isolated(cube) {
        true => " Its program goes on where it was frozen, or starts again.",
        false => "",
    };
    Ok(format!(
        "Cube      {name}\n\
         So far    {present}\n\
         Effect    it may connect again to everything that is permitted.{frozen}"
    ))
}

/// Takes it back.
///
/// # Errors
///
/// Fails if the Cube is not cut off, or if its program cannot go on.
pub fn release(cube: &Cube) -> Result<String, Failure> {
    preview_release(cube)?;
    fs::remove_file(cube.quarantine_file()).or_fail(ErrorCode::Unavailable, "cannot release it")?;
    set_frozen(cube, false)?;
    let name = cube.name();
    // If that does not work, it follows within a minute.
    let note = match refresh(name) {
        Ok(Some(Refreshed::InForce { .. }) | None) => "",
        _ => ". Its connections follow within a minute",
    };
    Ok(format!("cube {name} is released{note}"))
}

/// Freezes the present run, or lets it go on. Without one there is nothing to do.
fn set_frozen(cube: &Cube, frozen: bool) -> Result<(), Failure> {
    let Some(record) = Record::load(cube)? else {
        return Ok(());
    };
    let there = matches!(
        observe(cube, &record)?,
        Observed::Alive { .. } | Observed::Starting | Observed::Remains
    );
    if !there {
        return Ok(());
    }
    let what = if frozen {
        "cannot freeze the program of this Cube"
    } else {
        "the program of this Cube cannot go on"
    };
    freeze(&cube.instance(record.generation), frozen).or_fail(ErrorCode::UnknownOutcome, what)
}

fn tidy(reason: &str) -> String {
    let line = printable(reason).replace('\n', " ");
    let short: String = line.trim().chars().take(REASON).collect();
    if short.is_empty() {
        "no reason was given".to_owned()
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_are_read_and_follow_each_other() {
        let measures =
            ["limit", "separate", "isolate"].map(|word| word.parse::<Measure>().unwrap());
        assert!(measures.is_sorted());
        assert!("freeze".parse::<Measure>().is_err());
    }

    #[test]
    fn a_reason_is_one_line() {
        assert_eq!(
            tidy(" seen\u{1b}[2J\nin the logs "),
            "seen\u{fffd}[2J in the logs"
        );
        assert_eq!(tidy("  "), "no reason was given");
    }
}
