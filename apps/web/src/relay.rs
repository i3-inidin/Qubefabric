//! Passes messages on to `qf-api` without looking at them.
//!
//! `qf-api` greets every connection with a random number that has to be signed.
//! A browser therefore opens a channel first, and sends its messages afterwards, one
//! after the other.

use std::collections::HashMap;
use std::net::IpAddr;
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_crypto::random_name;
use qf_protocol::{Greeting, SOCKET, receive, send};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

/// `qf-api` closes a silent connection after this time anyway.
const LIFETIME: Duration = Duration::from_secs(10);
/// So many channels may wait for their next message, and so many of one address.
const MOST: usize = 16;
const SHARE: usize = 8;

/// The open channels.
#[derive(Default)]
pub struct Relay(Mutex<HashMap<String, Channel>>);

struct Channel {
    stream: UnixStream,
    since: Instant,
    /// The address from which it was opened.
    who: IpAddr,
}

impl Relay {
    fn channels(&self) -> MutexGuard<'_, HashMap<String, Channel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a channel and returns its name and the random number.
    pub fn open(&self, who: IpAddr) -> Result<Vec<u8>, Failure> {
        let what = "the server does not answer, is Qubefabric running?";
        let stream = UnixStream::connect(SOCKET).or_fail(ErrorCode::Unavailable, what)?;
        let greeting: Greeting = receive(&stream, Some(LIFETIME))?;
        let channel = random_name()?;
        self.keep(&channel, stream, who);
        let answer = json!({ "channel": channel, "nonce": greeting.nonce });
        Ok(answer.to_string().into_bytes())
    }

    /// Keeps a channel until its next message.
    fn keep(&self, channel: &str, stream: UnixStream, who: IpAddr) {
        let mut channels = self.channels();
        channels.retain(|_, one| one.since.elapsed() < LIFETIME);
        make_room(&mut channels, SHARE, |one| one.who == who);
        make_room(&mut channels, MOST, |_| true);
        let since = Instant::now();
        channels.insert(channel.to_owned(), Channel { stream, since, who });
    }

    /// Sends a message and waits for the answer. Without an answer, there is no such
    /// channel any more, and nobody got the message.
    pub fn send(&self, channel: &str, message: &[u8]) -> Result<Option<Vec<u8>>, Failure> {
        let found = self.channels().remove(channel);
        let found = found.filter(|one| one.since.elapsed() < LIFETIME);
        let Some(Channel { stream, who, .. }) = found else {
            return Ok(None);
        };
        let message: Value =
            serde_json::from_slice(message).or_fail(ErrorCode::Invalid, "message")?;
        send(&stream, &message)?;
        // Stopping a Cube takes as long as its manifest allows.
        let reply: Value = receive(&stream, None)?;
        self.keep(channel, stream, who);
        Ok(Some(reply.to_string().into_bytes()))
    }
}

/// Closes the oldest of these channels if there are too many. Nobody can lock others
/// out, and a browser simply opens another one.
fn make_room(channels: &mut HashMap<String, Channel>, most: usize, of: impl Fn(&Channel) -> bool) {
    let mut these: Vec<(Instant, String)> = channels
        .iter()
        .filter(|(_, one)| of(one))
        .map(|(name, one)| (one.since, name.clone()))
        .collect();
    these.sort();
    let surplus = (these.len() + 1).saturating_sub(most);
    for (_, name) in these.into_iter().take(surplus) {
        channels.remove(&name);
    }
}
