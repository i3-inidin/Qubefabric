//! Stops a Cube in an orderly way.

use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure};

use crate::cube::Cube;
use crate::process::Process;
use crate::record::{End, Record};
use crate::status::{Observed, observe};
use crate::{bundle, runc};

/// Time for cleaning up after the program has ended.
const CLEANUP: Duration = Duration::from_secs(20);
const KILL: i32 = 9;

/// Result of a stop request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The program has ended and nothing of it is left.
    Ended(End),
    /// The program was asked to stop but is still running. It was not harmed
    /// and may still finish by itself.
    StillRunning {
        /// How long the request waited.
        seconds: u32,
    },
}

/// Asks the program to stop with the signal its image names and waits.
///
/// With `force` the program is ended at once and loses unsaved work. That is a
/// decision of the administrator and never happens by itself.
///
/// # Errors
///
/// Fails if the Cube was never started, is just starting, or if its end cannot
/// be proven.
pub fn stop(cube: &Cube, force: bool) -> Result<Stopped, Failure> {
    let record = Record::load(cube)?.ok_or_else(|| {
        let text = format!("cube {} has never been started", cube.name());
        Failure::new(ErrorCode::Invalid, text)
    })?;
    match observe(cube, &record)? {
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
            if !end_process(&process, &record, force)? {
                return Ok(Stopped::StillRunning {
                    seconds: record.stop_timeout_seconds,
                });
            }
            finish(cube, record, supervised)
        }
        Observed::Ending => finish(cube, record, true),
        Observed::Gone => finish(cube, record, false),
    }
}

/// Returns whether the end is proven.
fn end_process(process: &Process, record: &Record, force: bool) -> Result<bool, Failure> {
    if force {
        // The first process of a Cube takes all others with it.
        process.signal(KILL)?;
        return process.wait(CLEANUP);
    }
    process.signal(record.stop_signal)?;
    process.wait(Duration::from_secs(record.stop_timeout_seconds.into()))
}

fn finish(cube: &Cube, mut record: Record, supervised: bool) -> Result<Stopped, Failure> {
    if !supervised {
        // Nobody else cleans up, so it is done here.
        runc::delete(cube, &cube.instance(record.generation))?;
        bundle::remove(cube)?;
        record.finish(cube, End::Unobserved)?;
        return Ok(Stopped::Ended(End::Unobserved));
    }
    let deadline = Instant::now() + CLEANUP;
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
