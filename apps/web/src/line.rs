//! Lines to browsers, on this server and from the internet.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use qf_crypto::PageLine;

/// A question must arrive, and an answer be read, within this time.
const PATIENCE: Duration = Duration::from_secs(10);

/// Reads and writes until a fixed moment, so nobody occupies a place by being slow.
pub struct Timed {
    stream: TcpStream,
    deadline: Instant,
}

/// Something that a browser is at the other end of.
pub trait Line: Read + Write {
    /// Allows the full time again, for the answer or the next question.
    fn renew(&mut self);
}

impl Timed {
    pub fn new(stream: TcpStream) -> Self {
        let deadline = Instant::now() + PATIENCE;
        // Answers are written in one piece, so waiting for more would only cost time.
        let _ = stream.set_nodelay(true);
        Self { stream, deadline }
    }

    fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(Some(left))
    }

    /// Whether the other side begins to encrypt. Waits for its first byte, which
    /// stays where it is.
    pub fn is_encrypted(&self) -> io::Result<bool> {
        const HANDSHAKE: u8 = 22;
        self.stream.set_read_timeout(self.left()?)?;
        let mut first = [0];
        Ok(self.stream.peek(&mut first)? == 1 && first == [HANDSHAKE])
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

impl Line for Timed {
    fn renew(&mut self) {
        self.deadline = Instant::now() + PATIENCE;
    }
}

impl Line for PageLine<Timed> {
    fn renew(&mut self) {
        self.below().renew();
    }
}
