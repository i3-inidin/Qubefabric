//! Replaces one Cube by its new version.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_flow::{Door, Opening};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, Id};

use super::job::{Job, Phase, Target, change, expect};
use super::report::note;
use super::steps::{Next, close, end, go};
use crate::cube::{Cube, Lock, STOCK};
use crate::door::{describe, open_door};
use crate::given::Safe;
use crate::health::{Condition, Health, health};
use crate::manifest::Manifest;
use crate::record::{End, Record};
use crate::status::{Observed, observe};
use crate::wanted::{self, Before};
use crate::watch::start_with;
use crate::{start, stock};

/// A program that ends within this time has not really started.
const PROBATION: Duration = Duration::from_secs(5);

pub(super) fn step(job: &Job, cube: &Cube) -> Result<Next, Failure> {
    let name = cube.name();
    match job.phase {
        Phase::Waiting => Ok(Next::Go),
        Phase::Emptying(since) => {
            let door = Door {
                opening: Opening::Nobody,
                cut: job.cut.get(name).cloned().unwrap_or_default(),
                ..Door::default()
            };
            let Some(left) = close(job, name, &door)? else {
                return Ok(Next::Gone);
            };
            if !left.is_empty() {
                return Ok(Next::Wait(format!("waits for {}", describe(&left))));
            }
            if !job.forced && is_at_work(cube)? {
                return Ok(Next::Wait(
                    "waits for the end of its present run".to_owned(),
                ));
            }
            // Noted first: from here on nobody starts it again by mistake.
            let next = change(job, |job| job.phase = Phase::Stopping(since))?;
            note(job, "nobody is connected, its program was asked to stop");
            Ok(go(next))
        }
        Phase::Stopping(_) => {
            if let Some(text) = end(cube, job.kill.contains(name))? {
                return Ok(Next::Wait(text));
            }
            let former = run(cube)?;
            let wanted = cube.is_wanted();
            let manifest = wanted::latest(cube).map(|manifest| manifest.source);
            Ok(go(change(job, |job| {
                job.phase = Phase::Finishing;
                job.former = former;
                job.former_wanted = wanted;
                job.former_manifest =
                    manifest.and_then(|manifest| String::from_utf8(manifest).ok());
            })?))
        }
        Phase::Finishing => finish(job, cube),
    }
}

/// Whether this is a Cube with a schedule that just does its work.
fn is_at_work(cube: &Cube) -> Result<bool, Failure> {
    let latest = wanted::latest(cube);
    if latest.is_none_or(|manifest| manifest.schedule.is_none()) {
        return Ok(false);
    }
    let Some(record) = Record::load(cube)? else {
        return Ok(false);
    };
    Ok(matches!(observe(cube, &record)?, Observed::Alive { .. }))
}

/// Starts the new version. There is no way back from here by itself, except if
/// its program has never run.
fn finish(job: &Job, cube: &Cube) -> Result<Next, Failure> {
    if cube.is_locked(Lock::Start) {
        return Ok(Next::Wait("the new version is starting".to_owned()));
    }
    // After an interruption it may be running already, or have failed.
    let started = match Record::load(cube)? {
        Some(record) if Some(&record.instance) != job.former.as_ref() => {
            match observe(cube, &record)? {
                Observed::Recorded(End::StartFailed(reason)) => return refused(job, cube, &reason),
                // The server has restarted before its program ran for long.
                Observed::Recorded(End::ServerRestarted) | Observed::Gone => false,
                _ => true,
            }
        }
        _ => false,
    };
    if !started {
        // The new run lets everybody in from its first moment on.
        open_door(cube.name())?;
        if let Err(reason) = start_with("renew", cube) {
            return refused(job, cube, &reason.to_string());
        }
    }
    wanted::succeed(cube, job.former_manifest.as_deref())?;
    let result = probation(cube)?;
    if job.check().is_err() {
        // Somebody has stopped it in the meantime.
        return Ok(Next::Gone);
    }
    stock::tidy();
    Ok(Next::Done(result))
}

/// The program of the new version has never run. The former one continues.
fn refused(job: &Job, cube: &Cube, reason: &str) -> Result<Next, Failure> {
    if job.check().is_err() {
        return Ok(Next::Gone);
    }
    let next = if wanted::restore(cube, &Before::of(job.way_back()))? {
        "The former version is started again"
    } else {
        "The former version does not start by itself, as its manifest says"
    };
    let text = format!("the new version did not start: {reason}\n{next}");
    let failure = Failure::new(ErrorCode::Unavailable, text);
    Ok(Next::Done(Err(failure)))
}

/// Watches the new version for its first seconds, or until it is certain whether it
/// works, and says how it does.
fn probation(cube: &Cube) -> Result<Result<String, Failure>, Failure> {
    let name = cube.name();
    let mut first = None;
    let began = Instant::now();
    let latest = wanted::latest(cube);
    // For one with a schedule, an end is no bad sign.
    let ends = latest.as_ref().is_some_and(|one| one.schedule.is_some());
    let patience = latest.and_then(|one| one.health).map(|one| one.patience());
    loop {
        let Some(record) = Record::load(cube)? else {
            let what = "the run of the new version is not noted anywhere";
            return Err(Failure::new(ErrorCode::UnknownOutcome, what));
        };
        let generation = *first.get_or_insert(record.generation);
        let instance = cube.instance(generation);
        let end = if record.generation == generation {
            match observe(cube, &record)? {
                Observed::Recorded(end) => Some(end.to_string()),
                Observed::Gone => Some("nobody saw how".to_owned()),
                _ => None,
            }
        } else {
            Some("and it was started again".to_owned())
        };
        match end {
            Some(end) if cube.is_wanted() && !ends => {
                let text = format!(
                    "the new version ran as {instance}, but its program has ended soon after its \
                     start, {end}\nTo return to the former version: qf cube back {name}"
                );
                return Ok(Err(Failure::new(ErrorCode::Unavailable, text)));
            }
            Some(end) => {
                let text = format!("the new version of cube {name} ran as {instance}, {end}");
                return Ok(Ok(text));
            }
            None if patience.is_some_and(|patience| began.elapsed() < patience) => {
                let health = health(cube, &instance);
                match health.as_ref().map(|health| health.condition) {
                    Some(Condition::Healthy) => {
                        let text = format!("cube {name} works as {instance} with the new version");
                        return Ok(Ok(text));
                    }
                    Some(Condition::Unhealthy) => return Ok(Err(useless(name, health))),
                    _ => sleep(Duration::from_millis(500)),
                }
            }
            None if began.elapsed() >= PROBATION => {
                let text = format!("cube {name} is running as {instance} with the new version");
                return Ok(Ok(text));
            }
            None => sleep(Duration::from_millis(200)),
        }
    }
}

fn useless(name: &Id, health: Option<Health>) -> Failure {
    let health = health.map_or_else(String::new, |health| health.to_string());
    let text = format!(
        "the new version of cube {name} runs, but {health}\n\
         To return to the former version: qf cube back {name}"
    );
    Failure::new(ErrorCode::Unavailable, text)
}

/// Random name of the latest run.
fn run(cube: &Cube) -> Result<Option<String>, Failure> {
    Ok(Record::load(cube)?.map(|record| record.instance))
}

/// Starts the new version of a Cube whose former one has stopped. Called in a
/// process of its own, so that the supervisor is nobody's child.
///
/// # Errors
///
/// Fails like [`start`](crate::start()), or if nothing is to be replaced.
pub fn renew(cube: &Cube, trust: &Trust, keys: &dyn Safe) -> Result<String, Failure> {
    let job = expect(&Target::Cube(cube.name().clone()))?;
    let manifest = job.manifest.as_ref();
    let Some(manifest) = manifest.filter(|_| job.phase == Phase::Finishing) else {
        let text = format!("cube {} is not ready for its new version", cube.name());
        return Err(Failure::new(ErrorCode::Conflict, text));
    };
    let manifest = Manifest::parse(manifest.as_bytes())?;
    let images = Path::new(STOCK);
    start::replace(cube, &manifest, images, trust, keys, Some(&job))
}
