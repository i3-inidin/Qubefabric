//! Makes sure that everything that is supposed to run does run.
//!
//! This is one process per server. It looks at all Cubes every second and lets a
//! separate helper start each one that is missing, so that one Cube that has to
//! wait never holds up another one.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use qf_service::{RUN, boot, uptime};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::process::{Signal, set_parent_process_death_signal};

use crate::cube::{Cube, Lock};
use crate::guard::Guard;
use crate::record::{End, Record};
use crate::room::{Logs, halted};
use crate::status::{Observed, observe, unclear};
use crate::stop::{Stopped, halt};
use crate::wanted::note;

/// How often to look.
const INTERVAL: Duration = Duration::from_secs(1);
/// Longest pause between two attempts, and how long a Cube has to run until
/// earlier failures are forgotten. In seconds.
const LONGEST: u64 = 60;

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
    let mut guard = Guard::new(logs);
    // Before the first Cube is started.
    guard.look();
    let guard = guard.run();
    let mut all: HashMap<Id, Attempts> = HashMap::new();
    loop {
        if guard.is_finished() {
            // Nobody watches over the logs any more. `qf-host` starts all anew.
            return Err(Failure::new(ErrorCode::Unavailable, what));
        }
        // A failure here says nothing about any Cube. It is tried again.
        if let (Ok(cubes), Ok(now), false) = (Cube::all(), uptime(), is_closing()) {
            for cube in cubes {
                look(&cube, now, &mut all);
            }
        }
        sleep(INTERVAL);
    }
}

fn look(cube: &Cube, now: u64, all: &mut HashMap<Id, Attempts>) {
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
    match missing(cube) {
        Ok(None) => {
            let since = *attempts.running_since.get_or_insert(now);
            if now.saturating_sub(since) >= LONGEST {
                attempts.count = 0;
            }
        }
        Ok(Some(why)) => {
            if attempts.running_since.take().is_some() || attempts.count == 0 {
                // It has just ended, or it is seen for the first time.
                note(cube, Some(&why));
            }
            if halted().is_some() {
                note(cube, Some("the logs cannot be written, see: qf server"));
            } else if now >= attempts.next {
                let cube = cube.clone();
                attempts.current = Some(spawn(move || start(&cube)));
            }
        }
        Err(failure) => note(cube, Some(&failure.to_string())),
    }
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

/// Lets a helper start the Cube. That way the supervisor of the Cube does not
/// become a child of this process.
fn start(cube: &Cube) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let output = Command::new(program)
        .args(["resume", cube.name().as_str()])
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

/// Exists once the server is shutting down.
fn closing() -> PathBuf {
    Path::new(RUN).join("closing")
}

pub(crate) fn is_closing() -> bool {
    closing().exists()
}

/// Asks all Cubes to finish their work, because the server is shutting down.
/// They are started again after that. Returns what did not end in time.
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
    Record::load(cube).ok()??;
    match halt(cube, false) {
        Ok(Stopped::Ended(_)) => None,
        Ok(Stopped::StillRunning { seconds, .. }) => Some(format!(
            "cube {} is still running after {seconds} s, the system ends it",
            cube.name()
        )),
        Err(failure) => Some(failure.to_string()),
    }
}
