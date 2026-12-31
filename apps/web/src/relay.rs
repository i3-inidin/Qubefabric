//! Passes messages on to `qf-api` without looking at them.
//!
//! `qf-api` greets every connection with a random number that has to be signed.
//! A browser therefore opens a channel first, and sends its message afterwards.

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
/// So many channels may wait for a message, and so many of one address.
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
        let mut channels = self.channels();
        channels.retain(|_, one| one.since.elapsed() < LIFETIME);
        make_room(&mut channels, SHARE, |one| one.who == who);
        make_room(&mut channels, MOST, |_| true);
        let since = Instant::now();
        channels.insert(channel.clone(), Channel { stream, since, who });
        drop(channels);
        let answer = json!({ "channel": channel, "nonce": greeting.nonce });
        Ok(answer.to_string().into_bytes())
    }

    /// Sends the only message of a channel and waits for the answer.
    pub fn send(&self, channel: &str, message: &[u8]) -> Result<Vec<u8>, Failure> {
        let found = self.channels().remove(channel);
        let Channel { stream, .. } = found.ok_or_else(|| {
            let text = "the connection was closed, please try again";
            Failure::new(ErrorCode::Unavailable, text)
        })?;
        let message: Value =
            serde_json::from_slice(message).or_fail(ErrorCode::Invalid, "message")?;
        send(&stream, &message)?;
        // Stopping a Cube takes as long as its manifest allows.
        let reply: Value = receive(&stream, None)?;
        Ok(reply.to_string().into_bytes())
    }
}

/// Closes the oldest of these channels if there are too many. Nobody can lock others
/// out, and a browser sends its message right after opening one.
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
