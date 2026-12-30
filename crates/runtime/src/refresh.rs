//! Lets a running Cube know that permissions have changed.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_flow::Caller;
use qf_protocol::{receive, send};
use qf_service::{meeting_place, supervisors};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

/// Longer than a supervisor needs, even if it has to end the endpoint.
const PATIENCE: Duration = Duration::from_secs(12);
/// Before asking again.
const PAUSE: Duration = Duration::from_millis(100);

/// How the new permissions took effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Refreshed {
    /// They are in force.
    InForce {
        /// So many connections had to end and are gone.
        ended: usize,
        /// What does not work although it is permitted.
        problems: Vec<String>,
        /// Who has open connections to it, seen from the gateway in both
        /// directions.
        callers: Vec<Caller>,
    },
    /// They could not be put in force. All connections of the Cube were ended
    /// instead, for this reason.
    AllEnded(String),
    /// They could not be renewed, so everything is as before. Only as an answer
    /// to somebody who just looks.
    Unclear(String),
}

/// Why somebody asks a supervisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Wish {
    /// Something was withdrawn or permitted. If it cannot be put in force, all
    /// connections have to end.
    Change,
    /// To see who is connected, or to close the Cube to newcomers. If that does
    /// not work at the moment, nobody may suffer from it.
    Look,
}

impl Refreshed {
    /// There are no connections, and so nothing had to change.
    pub(crate) const fn nothing() -> Self {
        Self::InForce {
            ended: 0,
            problems: Vec::new(),
            callers: Vec::new(),
        }
    }
}

/// Puts the current permissions in force in a running Cube, or in the gateway to
/// the internet, and waits until that is confirmed. `None` means that it has no
/// endpoint and thus no connections.
///
/// # Errors
///
/// `UnknownOutcome` if its supervisor does not answer. Connections then end
/// when their time is over.
pub fn refresh(service: &Id) -> Result<Option<Refreshed>, Failure> {
    ask(service, Wish::Change)
}

/// The same without consequences for open connections if it does not work.
pub(crate) fn look(service: &Id) -> Result<Option<Refreshed>, Failure> {
    ask(service, Wish::Look)
}

fn ask(service: &Id, wish: Wish) -> Result<Option<Refreshed>, Failure> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let stream = match UnixStream::connect(path(service)) {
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
        if let Ok(refreshed) = send(&stream, &wish).and_then(|()| receive(&stream, Some(left))) {
            return Ok(Some(refreshed));
        }
        // A run that is just ending gives no answer. Soon it is gone.
        if Instant::now() >= deadline {
            let text = if service.is_internet() {
                "the gateway to the internet did not confirm the new permissions".to_owned()
            } else {
                format!("cube {service} did not confirm the new permissions")
            };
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
