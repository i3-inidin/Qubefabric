//! The smallest possible HTTPS client: one request per connection.
//!
//! An answer ends with the connection. Nothing is redirected and nothing is
//! remembered.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use openssl::ssl::{
    Ssl, SslContext, SslMethod, SslOptions, SslSessionCacheMode, SslStream, SslVerifyMode,
    SslVersion,
};
use openssl::x509::store::X509StoreBuilder;
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::Value;

use crate::config::{anchors, split};
use crate::credential::Credential;

/// Hybrid key exchange: secure as long as one of its two parts is. Without it,
/// whoever records the connection today could open the keys in the future.
const EXCHANGE: &str = "X25519MLKEM768";
/// The same for providers on the internet that may not know it yet.
const EXCHANGE_IF_KNOWN: &str = "X25519MLKEM768:X25519:P-256";
const CONNECT: Duration = Duration::from_secs(5);
const PATIENCE: Duration = Duration::from_secs(10);
/// Largest accepted answer.
const LIMIT: u64 = 256 * 1024;

/// An answer.
pub struct Response {
    /// Status code.
    pub status: u16,
    /// Content, or null if there was none.
    pub body: Value,
}

/// The way to one server.
pub struct Client<'a> {
    address: &'a str,
    context: SslContext,
}

impl<'a> Client<'a> {
    /// `authority` are the only certificates that vouch for the server. If there are
    /// none, those known to the system do. With a `credential`, this server proves
    /// itself, and the other one has to withstand quantum computers.
    pub fn new(
        address: &'a str,
        authority: &str,
        credential: Option<&Credential>,
    ) -> Result<Self, Failure> {
        let mut store = X509StoreBuilder::new().or_fail(ErrorCode::Unavailable, "KMS")?;
        if authority.is_empty() {
            let known = store.set_default_paths();
            known.or_fail(ErrorCode::Unavailable, "authorities of the system")?;
        } else {
            for anchor in anchors(authority)? {
                store
                    .add_cert(anchor)
                    .or_fail(ErrorCode::Invalid, "certificate of the KMS")?;
            }
        }
        let context = || {
            let mut context = SslContext::builder(SslMethod::tls_client())?;
            let (version, exchange) = if credential.is_some() {
                (SslVersion::TLS1_3, EXCHANGE)
            } else {
                (SslVersion::TLS1_2, EXCHANGE_IF_KNOWN)
            };
            context.set_min_proto_version(Some(version))?;
            context.set_groups_list(exchange)?;
            context.set_options(SslOptions::NO_TICKET);
            context.set_session_cache_mode(SslSessionCacheMode::OFF);
            context.set_cert_store(store.build());
            context.set_verify(SslVerifyMode::PEER);
            if let Some(credential) = credential {
                context.set_certificate(&credential.certificate)?;
                context.set_private_key(&credential.key)?;
            }
            Ok::<_, openssl::error::ErrorStack>(context.build())
        };
        let context = context().or_fail(ErrorCode::Unavailable, "cannot protect the connection")?;
        Ok(Self { address, context })
    }

    /// Host and port, as they stand in a request.
    pub fn host(&self) -> &str {
        let rest = self.address.trim_start_matches("https://");
        rest.split_once('/').map_or(rest, |(host, _)| host)
    }

    /// Sends data and reads the answer, which is JSON.
    pub fn post(
        &self,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Response, Failure> {
        let what = format!("the KMS {} does not answer", self.address);
        let mut stream = self.connect()?;
        let length = body.len().to_string();
        let host = ("host", self.host());
        let always = [host, ("content-length", &length), ("connection", "close")];
        let mut request = format!("POST {path} HTTP/1.1\r\n");
        for (name, value) in always.iter().chain(headers) {
            // A line break would begin a header of its own.
            if value.bytes().any(|byte| byte.is_ascii_control()) {
                let text = "the access to the KMS contains unexpected signs";
                return Err(Failure::new(ErrorCode::Invalid, text));
            }
            request.extend([name, ": ", value, "\r\n"]);
        }
        request.push_str("\r\n");
        let mut request = request.into_bytes();
        request.extend_from_slice(body);
        stream
            .write_all(&request)
            .or_fail(ErrorCode::Unavailable, &what)?;
        let mut data = Vec::new();
        // Whether the other side says goodbye properly does not matter: the
        // answer names its own length.
        let read = stream.take(LIMIT).read_to_end(&mut data);
        parse(&data).ok_or_else(|| match read {
            Err(error) => Failure::new(ErrorCode::Unavailable, format!("{what}: {error}")),
            Ok(_) => Failure::new(ErrorCode::Unavailable, format!("{what} understandably")),
        })
    }

    fn connect(&self) -> Result<SslStream<TcpStream>, Failure> {
        let (host, port, _) = split(self.address)?;
        let what = format!("the KMS {} cannot be reached", self.address);
        let places = (host, port).to_socket_addrs();
        let mut last = Err(Failure::new(ErrorCode::Unavailable, what.as_str()));
        for place in places.or_fail(ErrorCode::Unavailable, &what)? {
            last =
                TcpStream::connect_timeout(&place, CONNECT).or_fail(ErrorCode::Unavailable, &what);
            if last.is_ok() {
                break;
            }
        }
        let stream = last?;
        stream
            .set_read_timeout(Some(PATIENCE))
            .and_then(|()| stream.set_write_timeout(Some(PATIENCE)))
            .or_fail(ErrorCode::Unavailable, &what)?;
        let mut ssl = Ssl::new(&self.context).or_fail(ErrorCode::Unavailable, &what)?;
        // The certificate must have been issued for exactly this name.
        let named = match host.parse::<IpAddr>() {
            Ok(address) => ssl.param_mut().set_ip(address),
            Err(_) => ssl
                .set_hostname(host)
                .and_then(|()| ssl.param_mut().set_host(host)),
        };
        named.or_fail(ErrorCode::Unavailable, &what)?;
        ssl.connect(stream).map_err(|error| {
            let text = format!("no protected connection to the KMS: {error}");
            Failure::new(ErrorCode::Denied, text)
        })
    }
}

/// Signs in where the providers on the internet agree on the way (`OAuth` 2.0), and
/// returns the proof for further requests.
pub fn sign_in(client: &Client<'_>, path: &str, body: &str) -> Result<String, Failure> {
    let kind = [("content-type", "application/x-www-form-urlencoded")];
    let Response { status, body } = client.post(path, &kind, body.as_bytes())?;
    if status == 200 {
        return text(&body, "/access_token").map(str::to_owned);
    }
    let reason = text(&body, "/error_description").or_else(|_| text(&body, "/error"));
    Err(refusal(status, "sign-in", reason.unwrap_or_default()))
}

/// Fields as a web form sends them.
pub fn form(fields: &[(&str, &str)]) -> String {
    let fields = fields.iter().map(|(name, value)| {
        let value = value.bytes().map(|byte| match byte {
            b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            byte if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            byte => format!("%{byte:02X}"),
        });
        format!("{name}={}", value.collect::<String>())
    });
    fields.collect::<Vec<_>>().join("&")
}

/// The opposite of [`qf_crypto::bytes::web_text`].
pub fn read_web_text(text: &str) -> Option<Vec<u8>> {
    let mut text = text
        .trim_end_matches('=')
        .replace('-', "+")
        .replace('_', "/");
    while text.len() % 4 != 0 {
        text.push('=');
    }
    qf_crypto::bytes::read(&text)
}

/// The reason of a refusal for people.
pub fn refusal(status: u16, what: &str, reason: &str) -> Failure {
    let (code, text) = match status {
        503 => (ErrorCode::Unavailable, "the KMS is sealed or not ready"),
        500.. | 429 => (ErrorCode::Unavailable, "the KMS has a fault"),
        _ => (ErrorCode::Denied, "the KMS refuses this server"),
    };
    let text = format!("{text}, {what}: {reason} (status {status})");
    Failure::new(code, text)
}

/// A text at this place of the answer.
pub fn text<'a>(answer: &'a Value, place: &str) -> Result<&'a str, Failure> {
    let found = answer.pointer(place).and_then(Value::as_str);
    found.ok_or_else(unexpected)
}

pub fn unexpected() -> Failure {
    Failure::new(ErrorCode::Unavailable, "unexpected answer of the KMS")
}

fn parse(data: &[u8]) -> Option<Response> {
    let end = data.windows(4).position(|window| window == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&data[..end]).ok()?;
    let body = &data[end + 4..];
    let mut lines = head.split("\r\n");
    let status: &str = lines.next()?.strip_prefix("HTTP/1.")?;
    let status: u16 = status.get(2..5)?.parse().ok()?;
    let header = |wanted: &str| {
        lines.clone().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case(wanted).then(|| value.trim())
        })
    };
    let chunked =
        header("transfer-encoding").is_some_and(|how| how.eq_ignore_ascii_case("chunked"));
    let body = if chunked {
        join_chunks(body)?
    } else {
        // An answer that was cut off must not be taken for a complete one.
        if let Some(length) = header("content-length")
            && length.parse() != Ok(body.len())
        {
            return None;
        }
        body.to_vec()
    };
    let body = match serde_json::from_slice(&body) {
        Ok(value) => value,
        // A refusal counts, whatever it says.
        Err(_) if body.is_empty() || status >= 400 => Value::Null,
        Err(_) => return None,
    };
    Some(Response { status, body })
}

/// Puts an answer together that came in pieces. All of them have to be there.
fn join_chunks(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut whole = Vec::new();
    loop {
        let end = data.windows(2).position(|window| window == b"\r\n")?;
        let size = std::str::from_utf8(&data[..end]).ok()?;
        let size = size.split(';').next()?.trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        data = &data[end + 2..];
        if size == 0 {
            return Some(whole);
        }
        whole.extend_from_slice(data.get(..size)?);
        data = data.get(size..)?.strip_prefix(b"\r\n")?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_survive_their_way() {
        for data in [&b""[..], b"a", b"ab", b"abc", &[0xff, 0xfe, 0xfd, 0xfc]] {
            let text = qf_crypto::bytes::web_text(data);
            assert_eq!(read_web_text(&text).unwrap(), data);
        }
        assert_eq!(form(&[("a", "1&b=2 ~"), ("c", "")]), "a=1%26b%3D2%20~&c=");
    }

    #[test]
    fn only_complete_answers_are_accepted() {
        let answer = parse(b"HTTP/1.0 200 OK\r\nContent-Length: 7\r\n\r\n{\"a\":1}").unwrap();
        assert_eq!((answer.status, &answer.body["a"]), (200, &Value::from(1)));
        assert_eq!(
            parse(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap().status,
            204
        );
        let pieces = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            3;x=1\r\n{\"a\r\n4\r\n\":1}\r\n0\r\n\r\n";
        assert_eq!(parse(pieces).unwrap().body["a"], Value::from(1));
        assert!(parse(&pieces[..pieces.len() - 8]).is_none());
        let refusal = parse(b"HTTP/1.1 403 Forbidden\r\n\r\n<html>").unwrap();
        assert_eq!((refusal.status, refusal.body), (403, Value::Null));
        for wrong in [
            &b"HTTP/1.0 200 OK\r\nContent-Length: 9\r\n\r\n{\"a\":1}"[..],
            b"HTTP/1.0 200 OK\r\n\r\n{\"a\":",
            b"HTTP/1.0 200 OK\r\n",
            b"SSH-2.0\r\n\r\n",
            b"",
        ] {
            assert!(parse(wrong).is_none());
        }
    }
}
