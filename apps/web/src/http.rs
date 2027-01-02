//! As much HTTP/1.1 as a browser needs here: one request after the other, known
//! lengths only.

use std::io::{self, Read, Write};

/// Instead of a status: nobody has asked for anything, so nobody waits for an answer.
pub const SILENCE: u16 = 0;

const HEAD_LIMIT: usize = 16 * 1024;
/// A manifest with a certificate fits easily.
const BODY_LIMIT: usize = 4 * 1024 * 1024;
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
Cache-Control: no-store\r\n";
/// Shorter than somebody really waits, so that no request comes at the last moment.
const STAY: &str = "Connection: keep-alive\r\nKeep-Alive: timeout=6\r\n";
const LEAVE: &str = "Connection: close\r\n";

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
    pub fn read(mut source: impl Read) -> Result<Self, u16> {
        let data = &mut Vec::new();
        let mut part = [0; 8192];
        let mut more = |data: &mut Vec<u8>| match source.read(&mut part) {
            Ok(0) | Err(_) if data.is_empty() => Err(SILENCE),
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
        // Nobody may hide a second request behind the first one.
        if data.len() > end + 4 + length {
            return Err(400);
        }
        request.body = data.split_off(end + 4);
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

    /// Whether another request may follow on the same line.
    pub fn stays(&self) -> bool {
        !self
            .header("connection")
            .is_some_and(|word| word.eq_ignore_ascii_case("close"))
    }

    /// The value of a header, given in lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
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

    /// Sends it. If the browser `stays`, it can ask for more on the same line.
    pub fn write(&self, mut stream: impl Write, stays: bool) -> io::Result<()> {
        // The words after the number are for people only.
        let head = format!(
            "HTTP/1.1 {} .\r\nContent-Type: {}\r\nContent-Length: {}\r\n{PROTECTION}{}\r\n",
            self.status,
            self.kind,
            self.body.len(),
            if stays { STAY } else { LEAVE },
        );
        // In one piece, a short answer needs only one parcel.
        stream.write_all(&[head.as_bytes(), &self.body].concat())?;
        stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Request, u16> {
        Request::read(text.as_bytes())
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
            ("GET / HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\n\r\n", 400),
            ("", SILENCE),
        ] {
            assert_eq!(parse(text).unwrap_err(), status, "{text}");
        }
        assert!(parse("GET / HTTP/1.1\r\n\r\n").unwrap().stays());
        let last = parse("GET / HTTP/1.1\r\nConnection: Close\r\n\r\n");
        assert!(!last.unwrap().stays());
        let long = format!("GET / HTTP/1.1\r\nA: {}", "x".repeat(40_000));
        assert_eq!(parse(&long).unwrap_err(), 431);
    }
}
