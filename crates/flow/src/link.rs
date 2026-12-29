//! What an endpoint and the supervisor of its run say to each other. One JSON
//! document per line, over a connection that only these two have.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;

use qf_capability::Passport;
use qf_crypto::bytes;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const LIMIT: u64 = 16 * 1024 * 1024;
const WHAT: &str = "connection between endpoint and supervisor";

/// From the supervisor.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    /// From now on this is permitted and nothing else.
    Renew(Box<Passport>),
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
/// Fails if the other side is gone.
pub fn say<T: Serialize>(mut link: &UnixStream, value: &T) -> Result<(), Failure> {
    let mut line = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, WHAT)?;
    line.push(b'\n');
    link.write_all(&line).or_fail(ErrorCode::Unavailable, WHAT)
}

/// Reads one document after the other.
pub struct Ear(BufReader<UnixStream>);

impl Ear {
    /// Listens to the other side.
    #[must_use]
    pub fn new(link: UnixStream) -> Self {
        Self(BufReader::new(link))
    }

    /// Waits for the next document.
    ///
    /// # Errors
    ///
    /// Fails if the other side is gone or says something else.
    pub fn hear<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        let mut line = Vec::new();
        let mut limited = (&mut self.0).take(LIMIT);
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
