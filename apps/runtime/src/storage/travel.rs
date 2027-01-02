//! Takes the data of a volume to another partition. That takes a while, so a process
//! of its own does it.

use std::time::{Duration, Instant};

use qf_storage::Purpose;
use qf_types::{ErrorCode, Failure, Id, now};
use qf_volume::{Volume, expect_room, relocate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::uses::{called, parse};
use crate::job::Job;
use crate::{unknown, volumes};

const JOB: Job = Job {
    name: "volume",
    what: "a volume is being moved",
};
const MIB: u64 = 1024 * 1024;

/// How far the present or latest work is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// What exactly, for people.
    about: String,
    started: u64,
    ended: Option<u64>,
    /// What is done, for people.
    detail: String,
    failure: Option<String>,
}

fn prepare(cube: &str, name: &str, to: &str) -> Result<(Volume, Option<Id>), Failure> {
    let (volume, place) = (volumes::find(cube, name)?, parse(to)?);
    volumes::unused(&volume)?;
    if volume.place() == place.as_ref() {
        let text = format!("volume {name} is on {} already", called(place.as_ref()));
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    expect_room(place.as_ref(), volume.size_mib())?;
    Ok((volume, place))
}

/// Says what moving it means.
pub(super) fn preview(cube: &str, name: &str, to: &str) -> Result<String, Failure> {
    let (volume, place) = prepare(cube, name, to)?;
    Ok(format!(
        "Move      volume {name} of cube {cube}, {} MiB\n\
         From      {}\n\
         To        {}\n\
         Steps     the encrypted file is copied, then the copy is used and the former one is\n\
         \u{20}         deleted. If anything fails, it stays where it is\n\
         Meanwhile cube {cube} cannot start. Start it again afterwards",
        volume.size_mib(),
        called(volume.place()),
        called(place.as_ref())
    ))
}

pub(super) fn begin(cube: &str, name: &str, to: &str) -> Result<String, Failure> {
    prepare(cube, name, to)?;
    JOB.begin(&["volume-work", cube, name, to], &[])?;
    Ok(format!("volume {name} of cube {cube} is being moved"))
}

/// Does it.
pub fn work(words: &[&str]) -> Result<(), Failure> {
    let ["volume-work", cube, name, to] = words else {
        return Err(unknown());
    };
    let _lock = JOB.enter()?;
    let (volume, place) = (volumes::find(cube, name)?, parse(to)?);
    let mut state = State {
        about: format!("volume {name} of cube {cube} to {}", called(place.as_ref())),
        started: now(),
        ended: None,
        detail: "beginning".to_owned(),
        failure: None,
    };
    JOB.note(&state)?;
    JOB.started()?;
    let all = volume.size_mib();
    let mut told = Instant::now();
    let result = relocate(&volume, place, &mut |bytes| {
        if told.elapsed() > Duration::from_secs(1) {
            told = Instant::now();
            state.detail = format!("{} of {all} MiB", bytes / MIB);
            JOB.note(&state)?;
        }
        Ok(())
    });
    state.ended = Some(now());
    match &result {
        Ok(()) => state.detail = "done".to_owned(),
        Err(failure) => state.failure = Some(failure.to_string()),
    }
    JOB.note(&state)?;
    result
}

/// The latest one, as data.
pub(super) fn latest() -> Value {
    let mut latest = json!(JOB.read::<State>());
    if !latest.is_null() {
        latest["running"] = JOB.is_running().into();
    }
    latest
}

/// Name of the use as orders have it.
pub(super) const fn word(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Cubes => "cubes",
        Purpose::Machines => "machines",
    }
}
