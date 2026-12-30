//! What an endpoint and the supervisor of its run say to each other. One JSON
//! document per line, over a connection that only these two have.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Instant;

use qf_capability::Passport;
use qf_crypto::bytes;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Caller, Door, Names};

/// Longest document from the supervisor. All permissions of a Cube must fit.
pub const ORDERS: u64 = 16 * 1024 * 1024;
/// Longest document from an endpoint. Its supervisor does not trust it.
pub const EVENTS: u64 = 64 * 1024;
/// So much is handed over at once.
const PART: usize = 16 * 1024;
const WHAT: &str = "connection between endpoint and supervisor";

/// From the supervisor.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    /// From now on this is permitted and nothing else.
    Renew {
        /// What is permitted.
        passport: Box<Passport>,
        /// The addresses of all services this run ever had to do with.
        names: Names,
        /// Who may still come in.
        door: Door,
    },
    /// The program in the Cube has ended. Deliver what is still on its way.
    Finish,
}

/// From the endpoint.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    /// The endpoint listens and has this key. It permits nothing yet.
    Ready(#[serde(with = "bytes")] Vec<u8>),
    /// The new permissions are in force.
    Renewed {
        /// The confirmed state they are based on.
        revision: u64,
        /// Connections that had to end. None of them exists any more.
        ended: usize,
        /// What does not work although it is permitted.
        problems: Vec<String>,
        /// Who has open connections to this service.
        callers: Vec<Caller>,
    },
    /// The new permissions cannot be used. The endpoint does not continue.
    Rejected(String),
    /// Something worth knowing for the administrator.
    Note(String),
}

/// Sends one document.
///
/// # Errors
///
/// Fails if the other side is gone or has not taken everything by the deadline.
pub fn say<T: Serialize>(
    mut link: &UnixStream,
    value: &T,
    deadline: Option<Instant>,
) -> Result<(), Failure> {
    let mut line = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, WHAT)?;
    line.push(b'\n');
    // In small parts: the time limit of the kernel begins anew with each.
    for part in line.chunks(PART) {
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let text = format!("{WHAT}: the other side does not listen");
                return Err(Failure::new(ErrorCode::Unavailable, text));
            }
            link.set_write_timeout(Some(left))
                .or_fail(ErrorCode::Unavailable, WHAT)?;
        }
        link.write_all(part).or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    Ok(())
}

/// Reads one document after the other.
pub struct Ear {
    link: BufReader<UnixStream>,
    limit: u64,
}

impl Ear {
    /// Listens to the other side. No document may be longer than `limit` bytes.
    #[must_use]
    pub fn new(link: UnixStream, limit: u64) -> Self {
        Self {
            link: BufReader::new(link),
            limit,
        }
    }

    /// Waits for the next document.
    ///
    /// # Errors
    ///
    /// Fails if the other side is gone or says something else.
    pub fn hear<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        let mut line = Vec::new();
        let mut limited = (&mut self.link).take(self.limit);
        let read = limited.read_until(b'\n', &mut line);
        read.or_fail(ErrorCode::Unavailable, WHAT)?;
        if line.is_empty() {
            return Err(Failure::new(
                ErrorCode::Unavailable,
                format!("{WHAT} ended"),
            ));
        }
        serde_json::from_slice(&line).or_fail(ErrorCode::Invalid, WHAT)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_silent_or_talkative_side_is_no_danger() {
        let (here, there) = UnixStream::pair().unwrap();
        let long = "x".repeat(4 * 1024 * 1024);
        let began = Instant::now();
        let deadline = began + Duration::from_millis(300);
        assert!(say(&here, &long, Some(deadline)).is_err());
        assert!(began.elapsed() < Duration::from_secs(3));
        // Half a document is not taken for a whole one.
        assert!(Ear::new(there, 1000).hear::<String>().is_err());

        let (here, there) = UnixStream::pair().unwrap();
        say(&here, &Event::Note("a".to_owned()), None).unwrap();
        let heard = Ear::new(there, EVENTS).hear().unwrap();
        assert!(matches!(heard, Event::Note(text) if text == "a"));
    }
}
