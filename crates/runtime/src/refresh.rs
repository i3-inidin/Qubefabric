//! Lets a running Cube know that permissions have changed.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_protocol::receive;
use qf_service::{meeting_place, supervisors};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::cube::Cube;

/// Longer than a supervisor needs, even if it has to end the endpoint.
const PATIENCE: Duration = Duration::from_secs(12);
/// Before asking again.
const PAUSE: Duration = Duration::from_millis(100);

/// How the new permissions took effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Refreshed {
    /// They are in force. So many connections had to end and are gone.
    Ended(usize),
    /// They could not be put in force. All connections of the Cube were ended
    /// instead, for this reason.
    AllEnded(String),
}

/// Puts the current permissions in force in a running Cube and waits until that
/// is confirmed. `None` means that the Cube has no endpoint and thus no
/// connections.
///
/// # Errors
///
/// `UnknownOutcome` if its supervisor does not answer. Connections then end
/// when their time is over.
pub fn refresh(cube: &Cube) -> Result<Option<Refreshed>, Failure> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let stream = match UnixStream::connect(path(cube.name())) {
            // An endpoint never outlives its supervisor.
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(None);
            }
            stream => stream.or_fail(ErrorCode::UnknownOutcome, "supervisor")?,
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if let Ok(refreshed) = receive(&stream, Some(left)) {
            return Ok(Some(refreshed));
        }
        // A run that is just ending gives no answer. Soon it is gone.
        if Instant::now() >= deadline {
            let text = format!("cube {} did not confirm the new permissions", cube.name());
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        }
        sleep(PAUSE);
    }
}

/// Opens the place where a supervisor is reached. Only root can enter it.
pub(crate) fn open(name: &Id) -> Result<UnixListener, Failure> {
    let path = path(name);
    let _ = fs::remove_file(&path);
    UnixListener::bind(&path).or_fail(ErrorCode::Unavailable, "cannot supervise")
}

/// Removes the places where the run could be reached. Not every supervisor
/// lives long enough to do that itself.
pub(crate) fn remove_places(name: &Id) -> Result<(), Failure> {
    for path in [path(name), meeting_place(name)] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).or_fail(ErrorCode::Unavailable, "cannot remove a socket");
            }
            _ => {}
        }
    }
    Ok(())
}

fn path(name: &Id) -> PathBuf {
    supervisors().join(format!("{name}.sock"))
}
