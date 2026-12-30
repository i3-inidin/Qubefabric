//! Replaces one Cube by its new version.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_flow::{Door, Opening};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure};
use qf_volume::Keys;

use super::job::{Job, Phase, Target, change, expect};
use super::report::note;
use super::steps::{Next, close, end, go};
use crate::cube::{Cube, Lock};
use crate::door::{describe, open_door};
use crate::manifest::Manifest;
use crate::record::Record;
use crate::status::{Observed, observe};
use crate::watch::start_with;
use crate::{start, stock, wanted};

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
            };
            let Some(left) = close(job, name, &door)? else {
                return Ok(Next::Gone);
            };
            if !left.is_empty() {
                return Ok(Next::Wait(format!("waits for {}", describe(&left))));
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
            let manifest = wanted::latest(cube).map(|manifest| manifest.source);
            Ok(go(change(job, |job| {
                job.phase = Phase::Finishing;
                job.former = former;
                job.former_manifest =
                    manifest.and_then(|manifest| String::from_utf8(manifest).ok());
            })?))
        }
        Phase::Finishing => finish(job, cube),
    }
}

/// Starts the new version. There is no way back from here by itself, except if
/// its program has never run.
fn finish(job: &Job, cube: &Cube) -> Result<Next, Failure> {
    let name = cube.name();
    if cube.is_locked(Lock::Start) {
        return Ok(Next::Wait("the new version is starting".to_owned()));
    }
    // After an interruption it may be running already.
    if run(cube)? == job.former {
        // The new run lets everybody in from its first moment on.
        open_door(name)?;
        if let Err(reason) = start_with("renew", cube) {
            let next = if cube.is_wanted() {
                "The former version is started again"
            } else {
                "The former version does not start by itself, as its manifest says"
            };
            let text = format!("the new version did not start: {reason}\n{next}");
            let failure = Failure::new(ErrorCode::Unavailable, text);
            return Ok(Next::Done(Err(failure)));
        }
    }
    wanted::succeed(cube, job.former_manifest.as_deref())?;
    let Some(record) = Record::load(cube)? else {
        return Ok(Next::Gone);
    };
    let instance = cube.instance(record.generation);
    let began = Instant::now();
    while began.elapsed() < PROBATION {
        if let Observed::Recorded(end) = observe(cube, &record)?
            && cube.is_wanted()
        {
            let text = format!(
                "the new version runs as {instance}, but its program has ended soon after its \
                 start, {end}\nTo return to the former version: qf cube back {name}"
            );
            return Ok(Next::Done(Err(Failure::new(ErrorCode::Unavailable, text))));
        }
        sleep(Duration::from_millis(200));
    }
    if change(job, |_| {})?.is_none() {
        // Somebody has stopped it in the meantime.
        return Ok(Next::Gone);
    }
    stock::tidy();
    let text = format!("cube {name} is running as {instance} with the new version");
    Ok(Next::Done(Ok(text)))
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
pub fn renew(cube: &Cube, trust: &Trust, keys: &dyn Keys) -> Result<String, Failure> {
    let job = expect(&Target::Cube(cube.name().clone()))?;
    let Some(manifest) = job.manifest.filter(|_| job.phase == Phase::Finishing) else {
        let text = format!("cube {} is not ready for its new version", cube.name());
        return Err(Failure::new(ErrorCode::Conflict, text));
    };
    let manifest = Manifest::parse(manifest.as_bytes())?;
    start::replace(cube, &manifest, Path::new(crate::cube::STOCK), trust, keys)
}
