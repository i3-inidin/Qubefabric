//! Makes sure that everything that is supposed to run does run.
//!
//! This is one process per server. It looks at all Cubes every second and lets a
//! separate helper start each one that is missing, so that one Cube that has to
//! wait never holds up another one.

use std::collections::HashMap;
use std::fs;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use qf_service::{boot, closing, uptime};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::process::{Signal, set_parent_process_death_signal};

use crate::cube::{Cube, Lock};
use crate::guard::Guard;
use crate::health::{Condition, health};
use crate::quarantine::is_isolated;
use crate::record::{End, Record};
use crate::room::{Logs, halted};
use crate::schedule::{Step, local_minute, step};
use crate::status::{Observed, observe, unclear};
use crate::stop::{Stopped, halt};
use crate::update::{Upkeep, held};
use crate::version::renew_gateway;
use crate::wanted::note;
use crate::{stock, wanted};

/// How often to look.
const INTERVAL: Duration = Duration::from_secs(1);
/// Longest pause between two attempts, and how long a Cube has to run until
/// earlier failures are forgotten. In seconds.
const LONGEST: u64 = 60;
/// How often to ask for the time of day. In seconds.
const CLOCK: u64 = 5;
/// How often to look for images that nobody needs any more, and for a gateway of
/// an earlier version. In seconds.
const TIDY: u64 = 60;

/// Attempts to start one Cube.
#[derive(Default)]
struct Attempts {
    /// How many there were since it last ran well.
    count: u32,
    /// Seconds since the server started, at which the next one may begin.
    next: u64,
    /// The one that is under way.
    current: Option<JoinHandle<Result<(), String>>>,
    /// Since when it has been running.
    running_since: Option<u64>,
}

/// Watches over all Cubes, forever.
///
/// # Errors
///
/// Fails if the kernel does not cooperate at the beginning.
pub fn watch(logs: Arc<dyn Logs>) -> Result<(), Failure> {
    let what = "cannot watch over the Cubes";
    // Ends together with `qf-host`, which starts it again.
    set_parent_process_death_signal(Some(Signal::TERM)).or_fail(ErrorCode::Unavailable, what)?;
    let mut upkeep = Upkeep::new(Arc::clone(&logs));
    let mut guard = Guard::new(logs);
    // Before the first Cube is started.
    guard.look();
    let guard = guard.run();
    let mut all: HashMap<Id, Attempts> = HashMap::new();
    let mut clock = Clock::default();
    let mut tidied = uptime()?;
    loop {
        if guard.is_finished() {
            // Nobody watches over the logs any more. `qf-host` starts all anew.
            return Err(Failure::new(ErrorCode::Unavailable, what));
        }
        // A failure here says nothing about any Cube. It is tried again.
        if let (Ok(cubes), Ok(now), false) = (Cube::all(), uptime(), is_closing()) {
            for cube in cubes {
                look(&cube, now, &mut all, &mut clock);
            }
            upkeep.look();
            if now.saturating_sub(tidied) >= TIDY {
                tidied = now;
                stock::tidy();
                renew_gateway();
            }
        }
        sleep(INTERVAL);
    }
}

/// The minute at the place of this server. Asking for it takes a program, so that
/// happens every few seconds at most, and only if somebody wants to know.
#[derive(Default)]
struct Clock(Option<(u64, u64)>);

impl Clock {
    fn minute(&mut self, now: u64) -> Result<u64, Failure> {
        match self.0 {
            Some((at, minute)) if now.saturating_sub(at) < CLOCK => Ok(minute),
            _ => {
                let minute = local_minute()?;
                self.0 = Some((now, minute));
                Ok(minute)
            }
        }
    }
}

fn look(cube: &Cube, now: u64, all: &mut HashMap<Id, Attempts>, clock: &mut Clock) {
    if !cube.is_wanted() {
        all.remove(cube.name());
        return;
    }
    let attempts = all.entry(cube.name().clone()).or_default();
    if let Some(current) = attempts.current.take_if(|current| current.is_finished()) {
        attempts.count += 1;
        let pause = 1_u64 << attempts.count.min(6);
        attempts.next = now + pause.min(LONGEST);
        match current.join() {
            Ok(Ok(())) => note(cube, None),
            Ok(Err(reason)) => note(cube, Some(&reason)),
            Err(_) => note(cube, Some("the attempt to start it was interrupted")),
        }
    }
    if attempts.current.is_some() {
        return;
    }
    if held(cube.name()).unwrap_or(true) {
        // Its end is part of an update, which also brings it back.
        *attempts = Attempts::default();
        note(
            cube,
            Some("it is stopped for an update, see: qf update list"),
        );
        return;
    }
    if is_isolated(cube) {
        *attempts = Attempts::default();
        return note(cube, None);
    }
    match missing(cube) {
        Ok(None) => {
            let since = *attempts.running_since.get_or_insert(now);
            if now.saturating_sub(since) >= LONGEST {
                attempts.count = 0;
            }
        }
        Ok(Some(why)) => {
            match rests(cube, now, clock) {
                Ok(false) => {}
                Ok(true) => {
                    *attempts = Attempts::default();
                    note(cube, None);
                    return;
                }
                Err(failure) => return note(cube, Some(&failure.to_string())),
            }
            if attempts.running_since.take().is_some() || attempts.count == 0 {
                // It has just ended, or it is seen for the first time.
                note(cube, Some(&why));
            }
            if halted().is_some() {
                note(cube, Some("the logs cannot be written, see: qf server"));
            } else if let Some(owner) = missing_owner(cube) {
                // It can start right after it, whatever has been before.
                attempts.count = 0;
                attempts.next = now;
                let text = format!("it belongs to cube {owner}, which is not running");
                note(cube, Some(&text));
            } else if let Some(needed) = still_needed(cube) {
                let text = format!("it needs cube {needed}, which is not ready yet");
                note(cube, Some(&text));
            } else if now >= attempts.next {
                let cube = cube.clone();
                attempts.current = Some(spawn(move || start_with("resume", &cube)));
            }
        }
        Err(failure) => note(cube, Some(&failure.to_string())),
    }
}

/// Whether a Cube that does not run has a schedule and its next time has not come.
fn rests(cube: &Cube, now: u64, clock: &mut Clock) -> Result<bool, Failure> {
    let Some(schedule) = wanted::manifest(cube)?.schedule else {
        return Ok(false);
    };
    Ok(step(cube, &schedule, clock.minute(now)?)? == Step::Rest)
}

/// Says why a Cube is not running, or `None` if it is.
fn missing(cube: &Cube) -> Result<Option<String>, Failure> {
    if cube.is_locked(Lock::Start) {
        return Ok(None);
    }
    let Some(record) = Record::load(cube)? else {
        return Ok(Some("it has never been running".to_owned()));
    };
    let end = match observe(cube, &record)? {
        Observed::Starting | Observed::Alive { .. } | Observed::Ending => return Ok(None),
        Observed::Remains => return Err(unclear(cube)),
        Observed::Recorded(end) => end,
        Observed::Gone if record.boot != boot()? => End::ServerRestarted,
        Observed::Gone => End::Unobserved,
    };
    let instance = cube.instance(record.generation);
    Ok(Some(format!(
        "{instance} has ended, {end}. It is being started again"
    )))
}

/// The Cube to which this one belongs, if it does not run.
fn missing_owner(cube: &Cube) -> Option<String> {
    let owner = wanted::manifest(cube).ok()?.extends?.cube;
    let other = Cube::new(Id::parse(&owner).ok()?);
    let record = Record::load(&other).ok().flatten();
    let runs =
        record.is_some_and(|record| matches!(observe(&other, &record), Ok(Observed::Alive { .. })));
    (!runs).then_some(owner)
}

/// A Cube that has to run before this one, but does not yet.
fn still_needed(cube: &Cube) -> Option<Id> {
    let needs = |cube: &Cube| wanted::manifest(cube).map_or_else(|_| Vec::new(), |one| one.needs);
    // Two that need each other start in any order.
    let mutual = |other: &Cube| {
        let mut seen: Vec<Id> = Vec::new();
        let mut open = needs(other);
        while let Some(next) = open.pop() {
            if next == *cube.name() {
                return true;
            }
            if !seen.contains(&next) {
                open.extend(needs(&Cube::new(next.clone())));
                seen.push(next);
            }
        }
        false
    };
    let runs = |other: &Cube| {
        let Some(record) = Record::load(other).ok().flatten() else {
            return false;
        };
        let alive = matches!(observe(other, &record), Ok(Observed::Alive { .. }));
        // Without a check, nobody can know more.
        let health = health(other, &other.instance(record.generation));
        alive && health.is_none_or(|health| health.condition == Condition::Healthy)
    };
    // One that only runs at times may be over already.
    let always = |other: &Cube| wanted::manifest(other).is_ok_and(|one| one.schedule.is_none());
    let mut needs = needs(cube).into_iter().map(Cube::new);
    // One that nobody wants to run has no such manifest and would never come.
    let missing = needs.find(|other| always(other) && !runs(other) && !mutual(other));
    missing.map(|other| other.name().clone())
}

/// Lets a helper start the Cube. That way the supervisor of the Cube does not
/// become a child of this process.
pub(crate) fn start_with(word: &str, cube: &Cube) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let output = Command::new(program)
        .args([word, cube.name().as_str()])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(std::process::Child::wait_with_output)
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

pub(crate) fn is_closing() -> bool {
    closing().exists()
}

/// Asks all Cubes to finish their work, because the server is shutting down.
/// Whoever is still running when the time from the manifest is up is ended. The
/// system would do the same, only a minute and a half later, and with open volumes.
///
/// They are started again after that. Returns who had to be ended.
///
/// # Errors
///
/// Fails if the Cubes cannot be listed or would be started again at once.
pub fn shut_down() -> Result<Vec<String>, Failure> {
    let what = "cannot prepare the shutdown";
    fs::write(closing(), "").or_fail(ErrorCode::Unavailable, what)?;
    let stops: Vec<_> = Cube::all()?
        .into_iter()
        .map(|cube| spawn(move || end(&cube)))
        .collect();
    let results = stops.into_iter().filter_map(|stop| stop.join().ok()?);
    Ok(results.collect())
}

fn end(cube: &Cube) -> Option<String> {
    // Never started, or being started: the system ends the rest.
    let seconds = Record::load(cube).ok()??.stop_timeout_seconds;
    match halt(cube, true) {
        Ok(Stopped::Ended(End::Signal(9))) => Some(format!(
            "cube {} did not end within {seconds} s and was ended",
            cube.name()
        )),
        Ok(Stopped::Ended(_) | Stopped::NeverRan) => None,
        Ok(Stopped::StillRunning { .. }) => Some(format!(
            "cube {} cannot be ended, the system tries it",
            cube.name()
        )),
        Err(failure) => Some(failure.to_string()),
    }
}
