//! As much HTTP/1.1 as a browser needs here: one request per connection, known
//! lengths only.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const HEAD_LIMIT: usize = 16 * 1024;
/// A manifest with a certificate fits easily.
const BODY_LIMIT: usize = 4 * 1024 * 1024;
/// A request must arrive, and an answer be read, within this time.
const PATIENCE: Duration = Duration::from_secs(10);

/// What a browser may do with everything from here: only use what comes from
/// here, never show it inside of another page, and keep nothing.
const PROTECTION: &str = "\
Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; \
frame-ancestors 'none'; require-trusted-types-for 'script'\r\n\
Cross-Origin-Opener-Policy: same-origin\r\n\
Cross-Origin-Resource-Policy: same-origin\r\n\
Referrer-Policy: no-referrer\r\n\
X-Content-Type-Options: nosniff\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n";

/// A complete request.
#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// Reads a request. The error is the status that says what is wrong.
    pub fn read(stream: &TcpStream) -> Result<Self, u16> {
        let mut data = Vec::new();
        let source = Limited {
            stream,
            deadline: Instant::now() + PATIENCE,
        };
        Self::parse(source, &mut data)
    }

    fn parse(mut source: impl Read, data: &mut Vec<u8>) -> Result<Self, u16> {
        let mut part = [0; 8192];
        let mut more = |data: &mut Vec<u8>| match source.read(&mut part) {
            Ok(0) | Err(_) => Err(408_u16),
            Ok(count) => {
                data.extend_from_slice(&part[..count]);
                Ok(())
            }
        };
        let end = loop {
            if let Some(end) = data.windows(4).position(|four| four == b"\r\n\r\n") {
                break end;
            }
            if data.len() > HEAD_LIMIT {
                return Err(431);
            }
            more(data)?;
        };
        let mut request = Self::head(&data[..end]).ok_or(400_u16)?;
        // Anything but a plain length could be understood in two ways.
        if request.header("transfer-encoding").is_some() {
            return Err(400);
        }
        let length = match request.header("content-length") {
            None => 0,
            Some(length) => length.parse::<usize>().map_err(|_| 400_u16)?,
        };
        if length > BODY_LIMIT {
            return Err(413);
        }
        while data.len() < end + 4 + length {
            more(data)?;
        }
        request.body = data[end + 4..end + 4 + length].to_vec();
        Ok(request)
    }

    fn head(data: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(data).ok()?;
        let mut lines = text.split("\r\n");
        let mut words = lines.next()?.split(' ');
        let (method, path) = (words.next()?, words.next()?);
        if words.next()? != "HTTP/1.1" || words.next().is_some() {
            return None;
        }
        let mut headers: Vec<(String, String)> = Vec::new();
        for line in lines {
            let (name, value) = line.split_once(':')?;
            let name = name.to_ascii_lowercase();
            // A second value could contradict the first one.
            if headers.iter().any(|(known, _)| *known == name) {
                return None;
            }
            headers.push((name, value.trim().to_owned()));
        }
        Some(Self {
            method: method.to_owned(),
            path: path.to_owned(),
            headers,
            body: Vec::new(),
        })
    }

    /// The value of a header, given in lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// Reads until a fixed moment, so nobody occupies a place by being slow.
struct Limited<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl Read for Limited<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        let mut stream = self.stream;
        stream.read(buffer)
    }
}

/// An answer.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    /// Only a status.
    pub const fn empty(status: u16) -> Self {
        Self {
            status,
            kind: "text/plain; charset=utf-8",
            body: Vec::new(),
        }
    }

    /// Data for the page.
    pub const fn json(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            kind: "application/json",
            body,
        }
    }

    /// Sends it.
    pub fn write(&self, mut stream: &TcpStream) -> io::Result<()> {
        stream.set_write_timeout(Some(PATIENCE))?;
        // The words after the number are for people only.
        let head = format!(
            "HTTP/1.1 {} .\r\nContent-Type: {}\r\nContent-Length: {}\r\n{PROTECTION}\r\n",
            self.status,
            self.kind,
            self.body.len()
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Request, u16> {
        Request::parse(text.as_bytes(), &mut Vec::new())
    }

    #[test]
    fn a_request_is_read_completely() {
        let request = parse("POST /api/open HTTP/1.1\r\nHost: a\r\nContent-Length: 2\r\n\r\nhi");
        let request = request.unwrap();
        assert_eq!(
            (request.method.as_str(), &request.body[..]),
            ("POST", &b"hi"[..])
        );
        assert_eq!(request.header("host"), Some("a"));
    }

    #[test]
    fn unclear_requests_are_refused() {
        for (text, status) in [
            ("GET / HTTP/1.0\r\n\r\n", 400),
            ("GET /\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\nhost: b\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n", 413),
            ("POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nshort", 408),
            ("GET / HTTP/1.1\r\n", 408),
        ] {
            assert_eq!(parse(text).unwrap_err(), status, "{text}");
        }
        let long = format!("GET / HTTP/1.1\r\nA: {}", "x".repeat(40_000));
        assert_eq!(parse(&long).unwrap_err(), 431);
    }
}
