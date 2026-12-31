//! Port 80 of this server while an authority wants to see a proof and no website
//! is there that could show it.
//!
//! This part has root rights. So it does not try to understand what comes in, but
//! gives everybody the same answer, which is no secret.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use qf_types::{ErrorCode, Failure, OrFail};

/// More simultaneous connections are closed at once.
const MOST: usize = 64;
/// How long one of them may stay silent.
const PATIENCE: Duration = Duration::from_secs(3);
/// A longer question is cut off.
const LONGEST: usize = 8 * 1024;
const PAUSE: Duration = Duration::from_millis(50);

/// Shows one answer until it is dropped. Then the port is free again.
pub struct Door {
    closed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Door {
    pub fn open(answer: &str) -> Result<Self, Failure> {
        let what = "the authority asks at port 80 of this server, but it cannot be used. \
                    Does another program use it?";
        let listener = TcpListener::bind("[::]:80")
            .or_else(|error| match error.kind() {
                ErrorKind::AddrInUse => Err(error),
                // A server without IPv6.
                _ => TcpListener::bind("0.0.0.0:80"),
            })
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener));
        let listener = listener.or_fail(ErrorCode::Conflict, what)?;
        let closed = Arc::new(AtomicBool::new(false));
        let (end, answer) = (Arc::clone(&closed), Arc::<str>::from(answer));
        let thread = spawn(move || {
            let open = Arc::new(AtomicUsize::new(0));
            while !end.load(Ordering::Relaxed) {
                let Ok((stream, _)) = listener.accept() else {
                    sleep(PAUSE);
                    continue;
                };
                if open.load(Ordering::Relaxed) >= MOST {
                    continue;
                }
                open.fetch_add(1, Ordering::Relaxed);
                let (open, answer) = (Arc::clone(&open), Arc::clone(&answer));
                spawn(move || {
                    // Somebody who leaves early only harms themselves.
                    let _ = tell(stream, &answer);
                    open.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Self {
            closed,
            thread: Some(thread),
        })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn tell(mut stream: TcpStream, answer: &str) -> std::io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut question = Vec::new();
    let mut part = [0; 1024];
    while !question.windows(4).any(|four| four == b"\r\n\r\n") {
        let count = stream.read(&mut part)?;
        if count == 0 || question.len() > LONGEST {
            return Ok(());
        }
        question.extend_from_slice(&part[..count]);
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
        answer.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_gets_the_answer_after_a_complete_question() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut here = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (there, _) = listener.accept().unwrap();
        let telling = spawn(move || tell(there, "token.answer"));
        here.write_all(b"GET /x HTTP/1.1\r\nHost: a\r\n\r\n")
            .unwrap();
        let mut seen = String::new();
        here.read_to_string(&mut seen).unwrap();
        telling.join().unwrap().unwrap();
        assert!(seen.starts_with("HTTP/1.1 200") && seen.ends_with("\r\n\r\ntoken.answer"));
    }
}
