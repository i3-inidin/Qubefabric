//! What a Cube says to the gateway to the internet, once both have
//! [greeted](crate::greeting) each other.

use std::net::SocketAddr;
use std::time::Duration;

use qf_crypto::{Channel, bytes};
use qf_types::{ErrorCode, Failure, quoted};
use serde::{Deserialize, Serialize};

use crate::Stop;
use crate::line::Line;

/// Longer than the gateway tries.
const PATIENCE: Duration = Duration::from_secs(20);

/// What a Cube wants from the gateway.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Wish {
    /// A connection to this address.
    Connect(SocketAddr),
    /// A conversation with this address in single parcels (UDP).
    Speak(SocketAddr),
    /// The answer to a question for a name, see [`dns`](crate::dns).
    Ask(#[serde(with = "bytes")] Vec<u8>),
}

/// What became of it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Outcome {
    /// The connection to this place is open, from here on data flows.
    Open(String),
    /// The answer.
    Answer(#[serde(with = "bytes")] Vec<u8>),
    /// The Cube may not do that.
    Denied(String),
    /// It may, but it did not work.
    Failed(String),
}

/// Asks the gateway for something. Its answer may be a refusal.
///
/// # Errors
///
/// Fails if the gateway does not answer or refuses.
pub fn wish(channel: Channel, stop: &Stop, wish: &Wish) -> Result<(Channel, Outcome), Failure> {
    let mut line = Line::new(channel, stop).wait_for(PATIENCE);
    line.send(wish)?;
    match line.receive()? {
        Outcome::Denied(text) => Err(Failure::new(ErrorCode::Denied, quoted(&text))),
        Outcome::Failed(text) => Err(Failure::new(ErrorCode::Unavailable, quoted(&text))),
        Outcome::Open(place) => Ok((line.channel, Outcome::Open(quoted(&place)))),
        outcome => Ok((line.channel, outcome)),
    }
}

/// Hears what a Cube wants.
///
/// # Errors
///
/// Fails if it says nothing or something else.
pub fn hear(channel: Channel, stop: &Stop) -> Result<(Channel, Wish), Failure> {
    let mut line = Line::new(channel, stop);
    let wish = line.receive()?;
    Ok((line.channel, wish))
}

/// Tells the Cube what became of its wish.
///
/// # Errors
///
/// Fails if it has gone in the meantime.
pub fn reply(channel: Channel, stop: &Stop, outcome: &Outcome) -> Result<Channel, Failure> {
    let mut line = Line::new(channel, stop);
    line.send(outcome)?;
    Ok(line.channel)
}
