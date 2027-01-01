//! Stops a Cube in an orderly way.

use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};

use crate::cleanup::clean_up;
use crate::cube::{Cube, Lock, create_private};
use crate::extension::patience;
use crate::process::Process;
use crate::quarantine::{is_isolated, refuse_isolated};
use crate::record::{End, Record};
use crate::status::{Observed, observe, observe_alone, unclear};
use crate::{update, wanted};

/// How long to wait for a start that is under way. Opening its volumes takes the
/// longest.
const STARTING: Duration = Duration::from_secs(30);
/// Time for cleaning up after the program has ended.
const CLEANUP: Duration = Duration::from_secs(20);
/// How often to look whether the program listens yet.
const LISTEN_INTERVAL: Duration = Duration::from_millis(50);
const KILL: i32 = 9;

/// Result of a stop request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The program has ended and nothing of it is left.
    Ended(End),
    /// It was supposed to run, but had never got that far.
    NeverRan,
    /// The program was asked to stop but is still running. It was not harmed
    /// and may still finish by itself.
    StillRunning {
        /// How long the request waited.
        seconds: u32,
        /// Whether the program noticed the request at all. If not, waiting
        /// longer does not help.
        noticed: bool,
    },
}

/// Asks the program to stop and waits. The Cube is not started again by itself
/// from then on, even if it is still running when this returns.
///
/// With `force` the program is ended when its time is up, and loses unsaved
/// work. It is asked first all the same. Forcing is a decision of the
/// administrator and never happens by itself.
///
/// # Errors
///
/// Fails if the Cube was never started, is just starting, or if its end cannot
/// be proven.
pub fn stop(cube: &Cube, force: bool) -> Result<Stopped, Failure> {
    if !force {
        refuse_isolated(cube)?;
    }
    if Record::load(cube)?.is_none() && !cube.is_wanted() {
        let text = format!("cube {} has never been started", cube.name());
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    wanted::forget(cube)?;
    // Whoever stops a Cube does not want it to come back with a new version.
    update::abandon(cube.name())?;
    halt(cube, force)
}

/// Stops without changing what is supposed to run.
pub(crate) fn halt(cube: &Cube, force: bool) -> Result<Stopped, Failure> {
    // Otherwise a start that is under way could let the program run after its
    // end was reported.
    let alone = cube.lock_within(Lock::Start, STARTING)?;
    let Some(record) = Record::load(cube)? else {
        return Ok(Stopped::NeverRan);
    };
    match observe_alone(cube, &record)? {
        Observed::Recorded(end) => Ok(Stopped::Ended(end)),
        Observed::Starting => {
            let text = format!("cube {} is still starting", cube.name());
            Err(Failure::new(ErrorCode::Conflict, text))
        }
        Observed::Alive {
            process,
            supervised,
            ..
        } => {
            drop(alone);
            let noticed = ask(cube, &process, &record, force)?;
            let mut ended = process.wait(Duration::ZERO)?;
            if force && !ended {
                // The first process of a Cube takes all others with it.
                process.signal(KILL)?;
                ended = process.wait(CLEANUP)?;
            }
            if ended {
                return finish(cube, record, supervised);
            }
            Ok(Stopped::StillRunning {
                seconds: record.stop_timeout_seconds,
                noticed,
            })
        }
        Observed::Ending => {
            drop(alone);
            finish(cube, record, true)
        }
        Observed::Remains if !force => Err(unclear(cube)),
        Observed::Remains | Observed::Gone => finish(cube, record, false),
    }
}

/// Whether the program was asked to stop and has used up its time.
pub(crate) fn is_overdue(cube: &Cube, record: &Record) -> bool {
    let asked = cube
        .asked_file()
        .metadata()
        .and_then(|note| note.modified());
    let waited = asked.ok().and_then(|at| at.elapsed().ok());
    waited.is_some_and(|waited| waited.as_secs() >= record.stop_timeout_seconds.into())
}

/// Sends the stop signal and waits until the program has ended or the time is
/// up. Returns whether the program could notice the signal.
///
/// The signal is sent once, as soon as the program listens. Repeating it would
/// be dangerous: some programs treat a second one as an order to break off.
///
/// Before a forced end, a stop command that already waited counts: the program
/// only gets the rest of its time. A full disk does not prevent a forced end.
fn ask(cube: &Cube, process: &Process, record: &Record, force: bool) -> Result<bool, Failure> {
    if is_isolated(cube) {
        // A frozen program hears nothing. Waiting for it makes no sense.
        return Ok(false);
    }
    let timeout = Duration::from_secs(record.stop_timeout_seconds.into());
    let deadline = Instant::now() + timeout;
    let asked = cube.asked_file();
    if let Ok(note) = asked.metadata() {
        // An earlier stop command already asked. Only wait this time.
        let since = note.modified().ok().and_then(|at| at.elapsed().ok());
        let waited = since.filter(|_| force).unwrap_or_default();
        process.wait(timeout.saturating_sub(waited))?;
        return Ok(true);
    }
    let mut before = false;
    while Instant::now() < deadline {
        // Twice in a row, so that a passing state does not count.
        let now = process.listens_to(record.stop_signal);
        if now && before {
            let noted = create_private(&asked);
            if !force {
                noted.or_fail(ErrorCode::Unavailable, "cannot note the stop")?;
            }
            process.signal(record.stop_signal)?;
            process.wait(deadline.saturating_duration_since(Instant::now()))?;
            return Ok(true);
        }
        before = now;
        if process.wait(LISTEN_INTERVAL)? {
            break;
        }
    }
    Ok(false)
}

fn finish(cube: &Cube, mut record: Record, supervised: bool) -> Result<Stopped, Failure> {
    if !supervised {
        // Nobody else cleans up, so it is done here.
        let instance = cube.instance(record.generation);
        clean_up(cube, &instance)?;
        record.finish(cube, End::Unobserved)?;
        return Ok(Stopped::Ended(End::Unobserved));
    }
    let deadline = Instant::now() + CLEANUP + Duration::from_secs(patience(cube));
    while Instant::now() < deadline {
        let current = Record::load(cube)?.unwrap_or_else(|| record.clone());
        if let Observed::Recorded(end) = observe(cube, &current)? {
            return Ok(Stopped::Ended(end));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(Failure::new(
        ErrorCode::UnknownOutcome,
        "the program has ended, but cleaning up did not finish",
    ))
}
