//! Closes a running Cube to newcomers before it is stopped.
//!
//! The wish lies in a file, so that it also applies to an endpoint that has to be
//! replaced in the meantime. It is gone after a restart of the server.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use qf_flow::{Caller, Door};
use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::quarantine::bar;
use crate::refresh::{Refreshed, look};

const WHAT: &str = "cannot close the Cube to newcomers";

/// What applies to this service.
pub(crate) fn door(service: &Id) -> Result<Door, Failure> {
    let bar = bar(service);
    wish(service).map(|door| Door { bar, ..door })
}

fn wish(service: &Id) -> Result<Door, Failure> {
    match fs::read(file(service)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Door::default()),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, WHAT)
        }
    }
}

/// Puts a door in force and returns who is still there.
pub(crate) fn set_door(service: &Id, door: &Door) -> Result<Vec<Caller>, Failure> {
    let path = file(service);
    fs::create_dir_all(place()).or_fail(ErrorCode::Unavailable, WHAT)?;
    let data = serde_json::to_vec(door).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&path, &data).or_fail(ErrorCode::Unavailable, WHAT)?;
    callers(service)
}

/// Lets everybody in again who is permitted to come.
pub(crate) fn open_door(service: &Id) -> Result<(), Failure> {
    if unlock(service)? {
        callers(service)?;
    }
    Ok(())
}

/// The same, but the Cube only notices with its next look. Returns whether it
/// was shut.
pub(crate) fn unlock(service: &Id) -> Result<bool, Failure> {
    match fs::remove_file(file(service)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        removed => {
            let what = "cannot open the Cube to newcomers";
            removed.or_fail(ErrorCode::Unavailable, what).map(|()| true)
        }
    }
}

/// All services with a door that is not simply open.
pub(crate) fn shut() -> Result<Vec<Id>, Failure> {
    let entries = match fs::read_dir(place()) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    let names = entries.filter_map(|entry| Id::parse(entry.ok()?.file_name().to_str()?).ok());
    Ok(names.collect())
}

/// Who has open connections to this service. Looking never cuts anybody off.
///
/// # Errors
///
/// Fails if that is not certain. It is not the same as nobody.
pub(crate) fn callers(service: &Id) -> Result<Vec<Caller>, Failure> {
    match look(service)? {
        Some(Refreshed::InForce { callers, .. }) => Ok(callers),
        // Without an endpoint there are no connections.
        None => Ok(Vec::new()),
        Some(Refreshed::AllEnded(reason) | Refreshed::Unclear(reason)) => {
            let text = format!("cannot see who is connected to {service}: {reason}");
            Err(Failure::new(ErrorCode::UnknownOutcome, text))
        }
    }
}

/// Names callers with the number of their connections.
pub(crate) fn describe(callers: &[Caller]) -> String {
    let words = callers.iter().map(|caller| {
        let count = caller.numbers.len();
        let unit = if count == 1 {
            "connection"
        } else {
            "connections"
        };
        let from = if caller.from.is_internet() {
            "the internet"
        } else {
            caller.from.as_str()
        };
        format!("{count} {unit} from {from}")
    });
    words.collect::<Vec<_>>().join(", ")
}

fn file(service: &Id) -> PathBuf {
    place().join(service.as_str())
}

fn place() -> PathBuf {
    Path::new(RUN).join("doors")
}
