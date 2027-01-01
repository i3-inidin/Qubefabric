//! Works on updates, one step after the other.
//!
//! Each job has a thread that looks at it every second. It remembers nothing by
//! itself: after a restart of the services, the next one continues from what is
//! noted in the job and from what is really running.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use qf_flow::{Caller, Door, Opening};
use qf_service::{boot, uptime};
use qf_types::{Failure, Id};

use super::job::{Job, Phase, Target, all, change, load, lock, open_stray_doors, remove};
use super::report::{URGENT, conclude, note};
use super::window::window;
use super::{replace, restart};
use crate::cube::Cube;
use crate::door::set_door;
use crate::record::Record;
use crate::room::Logs;
use crate::status::{Observed, observe};
use crate::stop::{Stopped, halt, is_overdue};
use crate::watch::is_closing;

const INTERVAL: Duration = Duration::from_secs(1);

/// All jobs that are being worked on.
pub(crate) struct Upkeep {
    logs: Arc<dyn Logs>,
    workers: HashMap<Target, JoinHandle<()>>,
}

/// What comes after a step.
pub(super) enum Next {
    /// The job has got further, look at it again.
    Go,
    /// It waits for this.
    Wait(String),
    /// It is over with this result.
    Done(Result<String, Failure>),
    /// Somebody has cancelled it.
    Gone,
}

impl Upkeep {
    pub(crate) fn new(logs: Arc<dyn Logs>) -> Self {
        Self {
            logs,
            workers: HashMap::new(),
        }
    }

    /// Makes sure that every job has a worker.
    pub(crate) fn look(&mut self) {
        self.workers.retain(|_, worker| !worker.is_finished());
        // If it does not work, the next look follows in a moment.
        let _ = open_stray_doors();
        for job in all().unwrap_or_default() {
            let target = job.target.clone();
            if !self.workers.contains_key(&target) {
                let logs = Arc::clone(&self.logs);
                let worker = spawn(move || work(&job.target, &*logs));
                self.workers.insert(target, worker);
            }
        }
    }
}

fn work(target: &Target, logs: &dyn Logs) {
    let name = target.to_string();
    let mut alarmed = false;
    while let Ok(Some(job)) = load(target) {
        if is_closing() {
            // Continues after the restart of the server.
            return;
        }
        match step(&job, logs) {
            Ok(Next::Go) => continue,
            Ok(Next::Wait(text)) => note(&job, &text),
            Ok(Next::Done(result)) => {
                let text = match &result {
                    Ok(text) => text.clone(),
                    Err(failure) => failure.to_string(),
                };
                logs.changed("update", &name, result.is_ok(), &text);
                conclude(&job, &result);
                // Last, so that whoever misses the job finds its result.
                if let Err(failure) = remove(&job) {
                    note(&job, &failure.to_string());
                }
                return;
            }
            Ok(Next::Gone) => return,
            // It may work in a moment, for example if a service just restarts.
            Err(failure) => note(&job, &failure.to_string()),
        }
        if !alarmed && is_urgent(&job) {
            alarmed = true;
            let text = "nobody new was let in for ten minutes, see: qf update list";
            logs.changed("update-waits", &name, false, text);
        }
        sleep(INTERVAL);
    }
}

fn is_urgent(job: &Job) -> bool {
    let (Phase::Emptying(since) | Phase::Stopping(since)) = job.phase else {
        return false;
    };
    uptime().is_ok_and(|now| now.saturating_sub(since) >= URGENT)
}

fn step(job: &Job, logs: &dyn Logs) -> Result<Next, Failure> {
    let boot = boot()?;
    if job.boot != boot {
        return resume(job, boot);
    }
    if let Some(next) = begin(job)? {
        return Ok(next);
    }
    match &job.target {
        Target::Cube(cube) => replace::step(job, &Cube::new(cube.clone())),
        Target::Server => restart::step(job, logs),
    }
}

/// The server has restarted since the latest step.
fn resume(job: &Job, boot: String) -> Result<Next, Failure> {
    if job.target == Target::Server {
        // Even if something else was the reason: its purpose is fulfilled.
        let text = "the server has restarted, its Cubes start again".to_owned();
        return Ok(Next::Done(Ok(text)));
    }
    let now = uptime()?;
    // The time counts anew, and the old connections are gone.
    Ok(go(change(job, |job| {
        job.boot = boot;
        job.cut.clear();
        job.kill.clear();
        if let Phase::Emptying(since) | Phase::Stopping(since) = &mut job.phase {
            *since = now;
        }
    })?))
}

/// Waits for the window. What has begun continues after its end, unless a person
/// is to decide about that. Returns nothing if the work can go on.
fn begin(job: &Job) -> Result<Option<Next>, Failure> {
    let window = window()?;
    let closed = match window {
        Some(window) if !job.forced && !window.is_open()? => Some(window),
        _ => None,
    };
    match (&job.phase, closed) {
        (Phase::Waiting, Some(window)) => {
            let text = format!("waits for the maintenance window {window}");
            Ok(Some(Next::Wait(text)))
        }
        (Phase::Waiting, None) => {
            // Under one lock, because two could begin at the same moment.
            let _lock = lock()?;
            let Some(mut now) = load(&job.target)?.filter(|now| now.name == job.name) else {
                return Ok(Some(Next::Gone));
            };
            if let Some(text) = in_the_way(job)? {
                return Ok(Some(Next::Wait(text)));
            }
            now.phase = Phase::Emptying(uptime()?);
            now.save()?;
            Ok(Some(Next::Go))
        }
        (Phase::Emptying(_), Some(window)) if window.ask && !job.prolonged => {
            if let Target::Cube(cube) = &job.target {
                // After a restart of the server its door would be open.
                let door = Door {
                    opening: Opening::Nobody,
                    cut: Vec::new(),
                    ..Door::default()
                };
                if close(job, cube, &door)?.is_none() {
                    return Ok(Some(Next::Gone));
                }
            }
            let text = format!(
                "the maintenance window {window} is over, and nobody new is let in. Please \
                 decide.\nTo continue: qf update continue {}",
                job.target.word()
            );
            Ok(Some(Next::Wait(text)))
        }
        _ => Ok(None),
    }
}

/// An update of a Cube and a restart of the server never happen at once.
pub(super) fn in_the_way(job: &Job) -> Result<Option<String>, Failure> {
    let begun = all()?.into_iter().find(|other| {
        let conflict = job.target == Target::Server || other.target == Target::Server;
        conflict && other.target != job.target && other.phase != Phase::Waiting
    });
    Ok(begun.map(|other| match other.target {
        Target::Cube(cube) => format!("waits until the update of cube {cube} is over"),
        Target::Server => "waits until this server has restarted".to_owned(),
    }))
}

pub(super) fn go(job: Option<Job>) -> Next {
    job.map_or(Next::Gone, |_| Next::Go)
}

/// Puts a door in force, unless the job was cancelled: then it must stay open.
/// Returns who is still there.
pub(super) fn close(job: &Job, cube: &Id, door: &Door) -> Result<Option<Vec<Caller>>, Failure> {
    let _lock = lock()?;
    if load(&job.target)?.is_none_or(|now| now.name != job.name) {
        return Ok(None);
    }
    set_door(cube, door).map(Some)
}

/// Asks a run to stop. Returns what it waits for, or nothing if it is over.
pub(super) fn end(cube: &Cube, kill: bool) -> Result<Option<String>, Failure> {
    let text = format!(
        "the program of cube {} was asked to stop, its time is up and it still runs.\n\
         A person can end it, unsaved work is lost then",
        cube.name()
    );
    let Some(record) = Record::load(cube)? else {
        return Ok(None);
    };
    // Its time counts only once, however often one looks.
    if !kill
        && is_overdue(cube, &record)
        && matches!(observe(cube, &record)?, Observed::Alive { .. })
    {
        return Ok(Some(text));
    }
    Ok(match halt(cube, kill)? {
        Stopped::Ended(_) | Stopped::NeverRan => None,
        Stopped::StillRunning { .. } => Some(text),
    })
}
