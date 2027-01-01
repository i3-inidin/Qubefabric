//! What a person can order about updates.

use std::collections::BTreeMap;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_crypto::random_name;
use qf_flow::{Door, Opening};
use qf_service::{boot, uptime};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, OrFail};

use super::job::{Job, Phase, Target, all, expect, load, lock};
use super::previews::{Seen, check_update, staying};
use super::report::{result, state};
use super::restart::running;
use super::steps::in_the_way;
use crate::cube::{Cube, STOCK};
use crate::door::{open_door, set_door, shut};
use crate::manifest::Manifest;
use crate::{stock, wanted};

/// So long a person waits for the end. After that they are told how to follow it.
const PATIENCE: Duration = Duration::from_secs(20);

/// Replaces a running Cube by a new version, as soon as nobody is connected to it
/// any more. Returns what became of it, or what it waits for.
///
/// # Errors
///
/// Fails if the image is not approved, if the Cube is not running, or if the new
/// version did not start.
pub fn order_update(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
) -> Result<String, Failure> {
    check_update(cube)?;
    let using = stock::using()?;
    stock::keep(images, &manifest.image, trust)?;
    let source = String::from_utf8(manifest.source.clone());
    let source = source.or_fail(ErrorCode::Invalid, "Cube manifest")?;
    let job = add(Target::Cube(cube.name().clone()), Some(source))?;
    // From here on the job itself names the image.
    drop(using);
    outcome(&job)
}

/// The same with the version from before the latest update.
///
/// # Errors
///
/// The same, and if there is no such version.
pub fn order_back(cube: &Cube, trust: &Trust) -> Result<String, Failure> {
    order_update(cube, &wanted::former(cube)?, Path::new(STOCK), trust)
}

/// Stops all Cubes one after the other without cutting anybody off, and restarts
/// the server.
///
/// # Errors
///
/// Fails if that was ordered already.
pub fn order_restart() -> Result<String, Failure> {
    outcome(&add(Target::Server, None)?)
}

fn add(target: Target, manifest: Option<String>) -> Result<Job, Failure> {
    let _lock = lock()?;
    if load(&target)?.is_some() {
        let text = format!(
            "an update of {target} is under way already. To break it off: qf update cancel {}",
            target.word()
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let job = Job {
        target,
        name: random_name()?,
        boot: boot()?,
        phase: Phase::Waiting,
        manifest,
        former: None,
        former_manifest: None,
        former_wanted: false,
        forced: false,
        cut: BTreeMap::new(),
        kill: Default::default(),
        prolonged: false,
        stopped: Default::default(),
    };
    job.save()?;
    Ok(job)
}

/// Waits a while for the end.
fn outcome(job: &Job) -> Result<String, Failure> {
    let began = Instant::now();
    while began.elapsed() < PATIENCE {
        sleep(Duration::from_millis(100));
        let now = load(&job.target)?.filter(|now| now.name == job.name);
        match (now, result(job)) {
            (None, Some((true, text))) => return Ok(text),
            (None, Some((false, text))) => return Err(Failure::new(ErrorCode::Unavailable, text)),
            (None, None) => return Ok("the update was cancelled".to_owned()),
            // It waits for the window or for somebody to leave.
            (Some(now), _) if state(&now).is_some() => match now.phase {
                Phase::Waiting => break,
                Phase::Emptying(_) if began.elapsed() >= PATIENCE / 4 => break,
                _ => {}
            },
            _ => {}
        }
    }
    let state = state(job).unwrap_or_else(|| "it is about to begin".to_owned());
    Ok(format!(
        "the update of {} is under way: {state}\nTo follow it: qf update list",
        job.target
    ))
}

/// Breaks an update off. Everybody is let in again, and what was stopped for it
/// starts again.
///
/// # Errors
///
/// Fails if there is none, or if its last step has begun.
pub fn cancel(target: &Target) -> Result<String, Failure> {
    let guard = lock()?;
    let job = expect(target)?;
    if job.phase == Phase::Finishing && *target != Target::Server {
        return Err(too_late(target));
    }
    job.delete()?;
    drop(guard);
    let mut notes = String::new();
    // Also those that have stopped: they are about to start again.
    for cube in shut()? {
        let concerned = match target {
            Target::Cube(own) => cube == *own,
            Target::Server => load(&Target::Cube(cube.clone()))?.is_none(),
        };
        if !concerned {
            continue;
        }
        if let Err(failure) = open_door(&cube) {
            notes.push_str(&format!("\nNote      cube {cube}: {failure}"));
        }
    }
    if let Some(text) = staying(&job) {
        notes.push_str(&format!("\nNote      {text}"));
    }
    Ok(format!(
        "the update of {target} is cancelled, everybody is let in again{notes}"
    ))
}

/// Lets an update continue after the end of the maintenance window.
///
/// # Errors
///
/// Fails if there is none.
pub fn prolong(target: &Target) -> Result<String, Failure> {
    let _lock = lock()?;
    let mut job = expect(target)?;
    job.prolonged = true;
    job.save()?;
    Ok(format!("the update of {target} continues"))
}

/// Does not wait any longer. `shown` is what the person has seen and confirmed:
/// exactly these connections are cut off, and exactly these programs are ended.
///
/// # Errors
///
/// Fails if somebody else has connected since then. Nobody new is let in from
/// then on, so the next attempt succeeds.
pub fn force(target: &Target, shown: &[u8]) -> Result<String, Failure> {
    let shown: Seen = serde_json::from_slice(shown).or_fail(ErrorCode::Invalid, "order")?;
    let guard = lock()?;
    let mut job = expect(target)?;
    if job.name != shown.job {
        let text = "this is another update by now, please look again";
        return Err(Failure::new(ErrorCode::Stale, text));
    }
    match job.phase {
        Phase::Waiting => {
            if let Some(text) = in_the_way(&job)? {
                return Err(Failure::new(ErrorCode::Conflict, text));
            }
            job.phase = Phase::Emptying(uptime()?);
        }
        Phase::Finishing => return Err(too_late(target)),
        Phase::Emptying(_) | Phase::Stopping(_) => {}
    }
    job.forced = true;
    job.save()?;
    let (cubes, opening) = match target {
        Target::Cube(cube) => (vec![cube.clone()], Opening::Nobody),
        // Those inside still need each other until it is their turn.
        Target::Server => (running()?.into_keys().collect(), Opening::Inside),
    };
    for cube in &cubes {
        let cut = Vec::new();
        set_door(
            cube,
            &Door {
                opening,
                cut,
                ..Door::default()
            },
        )?;
    }
    if !Seen::now(&job)?.is_part_of(&shown) {
        let text = "somebody else has connected since you looked. Nobody new is let in any more, \
                    please look again";
        return Err(Failure::new(ErrorCode::Stale, text));
    }
    job.cut = shown.open;
    job.kill = shown.stuck;
    job.save()?;
    drop(guard);
    outcome(&job)
}

fn too_late(target: &Target) -> Failure {
    let text = format!("the update of {target} is at its last step already");
    Failure::new(ErrorCode::Conflict, text)
}

/// Whether the server is being emptied for a restart.
pub(super) fn is_restarting() -> Result<bool, Failure> {
    let mut jobs = all()?.into_iter();
    Ok(jobs.any(|job| job.target == Target::Server && job.phase != Phase::Waiting))
}
