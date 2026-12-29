//! Passes messages on to `qf-api` without looking at them.
//!
//! `qf-api` greets every connection with a random number that has to be signed.
//! A browser therefore opens a channel first, and sends its message afterwards.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_crypto::random_name;
use qf_protocol::{Greeting, SOCKET, receive, send};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

/// `qf-api` closes a silent connection after this time anyway.
const LIFETIME: Duration = Duration::from_secs(10);
/// So many channels may wait for a message.
const MOST: usize = 16;

/// The open channels.
#[derive(Default)]
pub struct Relay(Mutex<HashMap<String, (UnixStream, Instant)>>);

impl Relay {
    fn channels(&self) -> MutexGuard<'_, HashMap<String, (UnixStream, Instant)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a channel and returns its name and the random number.
    pub fn open(&self) -> Result<Vec<u8>, Failure> {
        let what = "the server does not answer, is Qubefabric running?";
        let stream = UnixStream::connect(SOCKET).or_fail(ErrorCode::Unavailable, what)?;
        let greeting: Greeting = receive(&stream, Some(LIFETIME))?;
        let channel = random_name()?;
        let mut channels = self.channels();
        channels.retain(|_, (_, since)| since.elapsed() < LIFETIME);
        if channels.len() >= MOST {
            return Err(Failure::new(ErrorCode::Exhausted, "too many requests"));
        }
        channels.insert(channel.clone(), (stream, Instant::now()));
        drop(channels);
        let answer = json!({ "channel": channel, "nonce": greeting.nonce });
        Ok(answer.to_string().into_bytes())
    }

    /// Sends the only message of a channel and waits for the answer.
    pub fn send(&self, channel: &str, message: &[u8]) -> Result<Vec<u8>, Failure> {
        let found = self.channels().remove(channel);
        let (stream, _) = found.ok_or_else(|| {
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
