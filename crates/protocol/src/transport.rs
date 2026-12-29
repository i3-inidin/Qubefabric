//! One JSON document per line over a local connection.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Largest document. A manifest and an audit extract fit easily.
const LIMIT: usize = 4 * 1024 * 1024;
const WHAT: &str = "connection to the server";

/// Sends a document.
///
/// # Errors
///
/// Fails if the other side is gone or does not read.
pub fn send<T: Serialize>(mut stream: &UnixStream, value: &T) -> Result<(), Failure> {
    let mut data = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, WHAT)?;
    data.push(b'\n');
    stream
        .write_all(&data)
        .or_fail(ErrorCode::Unavailable, WHAT)
}

/// Receives a document. With `patience`, the complete document must arrive
/// within this time, so nobody can occupy a connection by being slow.
///
/// # Errors
///
/// Fails if the document is late, too large, incomplete or not understood.
pub fn receive<T: DeserializeOwned>(
    mut stream: &UnixStream,
    patience: Option<Duration>,
) -> Result<T, Failure> {
    let deadline = patience.map(|patience| Instant::now() + patience);
    stream
        .set_read_timeout(None)
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut data = Vec::new();
    let mut part = [0; 8192];
    loop {
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(broken("too slow"));
            }
            let limit = stream.set_read_timeout(Some(left));
            limit.or_fail(ErrorCode::Unavailable, WHAT)?;
        }
        let count = match stream.read(&mut part) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            count => count.or_fail(ErrorCode::Unavailable, WHAT)?,
        };
        if count == 0 {
            return Err(broken("closed early"));
        }
        data.extend_from_slice(&part[..count]);
        if data.last() == Some(&b'\n') {
            return serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, WHAT);
        }
        if data.len() > LIMIT {
            return Err(broken("too much data"));
        }
    }
}

fn broken(why: &str) -> Failure {
    Failure::new(ErrorCode::Unavailable, format!("{WHAT}: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_arrive_whole_or_not_at_all() {
        let (here, there) = UnixStream::pair().unwrap();
        let long = "x".repeat(50_000);
        let copy = long.clone();
        let sender = std::thread::spawn(move || send(&there, &copy));
        assert_eq!(receive::<String>(&here, None).unwrap(), long);
        sender.join().unwrap().unwrap();
        // The other side has gone.
        assert!(receive::<String>(&here, None).is_err());
    }

    #[test]
    fn nobody_waits_for_a_silent_client() {
        let (here, _there) = UnixStream::pair().unwrap();
        let started = Instant::now();
        assert!(receive::<String>(&here, Some(Duration::from_millis(50))).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
