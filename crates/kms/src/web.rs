//! The smallest possible HTTPS client: one request per connection.
//!
//! It speaks HTTP/1.0, so that an answer always comes in one piece and ends with
//! the connection. Nothing is redirected and nothing is remembered.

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

use crate::config::Kms;
use crate::credential::Credential;

/// Hybrid key exchange: secure as long as one of its two parts is. Without it,
/// whoever records the connection today could open the keys in the future.
const EXCHANGE: &str = "X25519MLKEM768";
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

/// The way to one KMS.
pub struct Client<'a> {
    kms: &'a Kms,
    context: SslContext,
}

impl<'a> Client<'a> {
    pub fn new(kms: &'a Kms, credential: &Credential) -> Result<Self, Failure> {
        let mut store = X509StoreBuilder::new().or_fail(ErrorCode::Unavailable, "KMS")?;
        for anchor in kms.anchors()? {
            store
                .add_cert(anchor)
                .or_fail(ErrorCode::Invalid, "certificate of the KMS")?;
        }
        let context = || {
            let mut context = SslContext::builder(SslMethod::tls_client())?;
            context.set_min_proto_version(Some(SslVersion::TLS1_3))?;
            context.set_groups_list(EXCHANGE)?;
            context.set_options(SslOptions::NO_TICKET);
            context.set_session_cache_mode(SslSessionCacheMode::OFF);
            context.set_cert_store(store.build());
            context.set_verify(SslVerifyMode::PEER);
            context.set_certificate(&credential.certificate)?;
            context.set_private_key(&credential.key)?;
            Ok::<_, openssl::error::ErrorStack>(context.build())
        };
        let context = context().or_fail(ErrorCode::Unavailable, "cannot protect the connection")?;
        Ok(Self { kms, context })
    }

    /// Sends JSON and reads the answer.
    pub fn post(&self, path: &str, token: &str, body: &Value) -> Result<Response, Failure> {
        let address = &self.kms.address;
        let what = format!("the KMS {address} does not answer");
        let mut stream = self.connect()?;
        let body = body.to_string();
        let token = if token.is_empty() {
            String::new()
        } else {
            format!("X-Vault-Token: {token}\r\n")
        };
        let host = address.trim_start_matches("https://");
        let request = format!(
            "POST {path} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n{token}\r\n{body}",
            body.len()
        );
        stream
            .write_all(request.as_bytes())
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
        let (host, port) = self.kms.place()?;
        let what = format!("the KMS {} cannot be reached", self.kms.address);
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

fn parse(data: &[u8]) -> Option<Response> {
    let end = data.windows(4).position(|window| window == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&data[..end]).ok()?;
    let body = &data[end + 4..];
    let mut lines = head.split("\r\n");
    let status = lines.next()?.strip_prefix("HTTP/1.")?;
    let status = status.get(2..5)?.parse().ok()?;
    let mut lengths = lines.filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())
    });
    // An answer that was cut off must not be taken for a complete one.
    if let Some(length) = lengths.next()
        && length != Some(body.len())
    {
        return None;
    }
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).ok()?
    };
    Some(Response { status, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_answers_are_accepted() {
        let answer = parse(b"HTTP/1.0 200 OK\r\nContent-Length: 7\r\n\r\n{\"a\":1}").unwrap();
        assert_eq!((answer.status, &answer.body["a"]), (200, &Value::from(1)));
        assert_eq!(
            parse(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap().status,
            204
        );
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
