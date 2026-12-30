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

use crate::refresh::{Refreshed, refresh};

const WHAT: &str = "cannot close the Cube to newcomers";

/// What applies to this service.
pub(crate) fn door(service: &Id) -> Result<Door, Failure> {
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
    let folder = path.parent().unwrap_or(Path::new(RUN));
    fs::create_dir_all(folder).or_fail(ErrorCode::Unavailable, WHAT)?;
    let data = serde_json::to_vec(door).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&path, &data).or_fail(ErrorCode::Unavailable, WHAT)?;
    callers(service)
}

/// Lets everybody in again who is permitted to come.
pub(crate) fn open_door(service: &Id) -> Result<(), Failure> {
    match fs::remove_file(file(service)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => {
            removed.or_fail(ErrorCode::Unavailable, "cannot open the Cube to newcomers")?;
            refresh(service).map(|_| ())
        }
    }
}

/// Who has open connections to this service.
pub(crate) fn callers(service: &Id) -> Result<Vec<Caller>, Failure> {
    Ok(match refresh(service)? {
        Some(Refreshed::InForce { callers, .. }) => callers,
        // Without an endpoint there are no connections.
        Some(Refreshed::AllEnded(_)) | None => Vec::new(),
    })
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
    Path::new(RUN).join("doors").join(service.as_str())
}
