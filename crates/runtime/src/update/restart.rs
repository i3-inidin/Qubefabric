//! Empties the server and restarts it.

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};
use std::thread::spawn;

use qf_flow::{Door, Opening};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use super::job::{Job, Phase, change};
use super::report::note;
use super::sequence::next;
use super::steps::{Next, close, end, go};
use crate::cube::Cube;
use crate::door::{callers, describe};
use crate::record::Record;
use crate::room::Logs;
use crate::status::{Observed, observe};
use crate::wanted;

pub(super) fn step(job: &Job, logs: &dyn Logs) -> Result<Next, Failure> {
    let running = running()?;
    if job.phase == Phase::Finishing {
        reboot()?;
        return Ok(Next::Wait("the server is about to restart".to_owned()));
    }
    if running.is_empty() {
        let text = "all Cubes have stopped";
        logs.changed("restart-server", &job.target.to_string(), true, text);
        return Ok(go(change(job, |job| job.phase = Phase::Finishing)?));
    }
    let turn = next(&needed(&running)?);
    let mut waits = Vec::new();
    // Who is still connected to those whose turn it is, from outside of a circle.
    let mut left = BTreeMap::new();
    for name in running.keys() {
        let circle = turn.get(name);
        if circle.is_none() && !job.forced {
            // Until its turn it serves everybody.
            continue;
        }
        let door = match circle {
            Some(_) => Door {
                opening: Opening::Nobody,
                cut: job.cut.get(name).cloned().unwrap_or_default(),
                ..Door::default()
            },
            // What a person has seen must not grow any more. Other Cubes still
            // need it.
            None => Door {
                opening: Opening::Inside,
                cut: Vec::new(),
                ..Door::default()
            },
        };
        let Some(mut callers) = close(job, name, &door)? else {
            return Ok(Next::Gone);
        };
        if let Some(circle) = circle {
            callers.retain(|caller| !circle.contains(&caller.from));
            if !callers.is_empty() {
                waits.push(format!("cube {name} still has {}", describe(&callers)));
            }
            left.insert(name, callers);
        }
    }
    // Those of a circle stop together, once nobody needs any of them.
    let is_free = |name: &Id| left.get(name).is_none_or(Vec::is_empty);
    let ready = left.keys().filter(|name| {
        let mut circle = turn.get(**name).into_iter().flatten();
        is_free(name) && circle.all(is_free)
    });
    let ready: Vec<Id> = ready.map(|name| (*name).clone()).collect();
    let asked: Vec<&str> = ready
        .iter()
        .filter(|name| !job.stopped.contains(*name))
        .map(Id::as_str)
        .collect();
    if !asked.is_empty() {
        note(job, &format!("asked to stop: {}", asked.join(", ")));
    }
    // Noted first, so that nobody starts them again.
    let Some(job) = change(job, |job| job.stopped.extend(ready.iter().cloned()))? else {
        return Ok(Next::Gone);
    };
    // All at once: those of a circle may wait for each other.
    let stops = ready.into_iter().map(|name| {
        let kill = job.kill.contains(&name);
        spawn(move || end(&Cube::new(name), kill))
    });
    let stops: Vec<_> = stops.collect();
    for stop in stops {
        match stop.join() {
            Ok(result) => waits.extend(result?),
            Err(_) => waits.push("a stop was interrupted".to_owned()),
        }
    }
    if waits.is_empty() {
        return Ok(Next::Go);
    }
    Ok(Next::Wait(waits.join("\n")))
}

/// Every Cube with a run that is not certainly over, and whom it needs.
pub(super) fn running() -> Result<BTreeMap<Id, Vec<Id>>, Failure> {
    let mut running = BTreeMap::new();
    for cube in Cube::all()? {
        let Some(record) = Record::load(&cube)? else {
            continue;
        };
        let observed = observe(&cube, &record)?;
        if !matches!(observed, Observed::Recorded(_) | Observed::Gone) {
            let needs = wanted::latest(&cube).map(|manifest| manifest.needs);
            running.insert(cube.name().clone(), needs.unwrap_or_default());
        }
    }
    Ok(running)
}

/// Who needs each of these Cubes: whoever says so, and whoever is connected.
fn needed(running: &BTreeMap<Id, Vec<Id>>) -> Result<BTreeMap<Id, BTreeSet<Id>>, Failure> {
    let mut needed = BTreeMap::new();
    for name in running.keys() {
        let mut above: BTreeSet<Id> = callers(name)?.into_iter().map(|one| one.from).collect();
        let others = running.iter().filter(|(_, needs)| needs.contains(name));
        above.extend(others.map(|(other, _)| other.clone()));
        above.remove(name);
        needed.insert(name.clone(), above);
    }
    Ok(needed)
}

fn reboot() -> Result<(), Failure> {
    let what = "cannot restart the server";
    let status = Command::new("/usr/bin/systemctl")
        .arg("reboot")
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .or_fail(ErrorCode::Unavailable, what)?;
    if status.success() {
        return Ok(());
    }
    Err(Failure::new(ErrorCode::Unavailable, what))
}
