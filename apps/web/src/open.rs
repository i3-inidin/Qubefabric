//! The way in from the internet: one port, always encrypted.
//!
//! It is open as long as `qf-runtime` provides a certificate for the name of this
//! server. A new one is used at once.

use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qf_crypto::PageKey;
use qf_desk::Crowd;
use qf_protocol::{OPEN_PORT, open_origin};
use qf_service::WEB_CERTIFICATE;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde::Deserialize;

use crate::http::Request;
use crate::line::Timed;
use crate::relay::Relay;
use crate::{say, serve};

/// More simultaneous connections are closed at once. Each may bring several MiB.
const MOST: usize = 96;
/// Most of them from one address. A browser keeps up to six.
const SHARE: usize = 24;
/// How often somebody looks for another certificate.
const INTERVAL: Duration = Duration::from_secs(2);

/// What `qf-runtime` provides.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Given {
    name: String,
    certificate: String,
    key: String,
}

/// What everybody needs who comes in.
struct Page {
    origin: String,
    key: PageKey,
}

/// Opens and closes the port. Never ends.
pub fn keep(relay: &Arc<Relay>) {
    let crowd = Crowd::new(MOST, SHARE);
    let mut present = None;
    let mut page: Option<Arc<Page>> = None;
    let mut door: Option<TcpListener> = None;
    loop {
        let given = match std::fs::read(WEB_CERTIFICATE) {
            Ok(given) => Some(given),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            // It is just being written.
            Err(_) => present.clone(),
        };
        if given != present {
            page = given.as_deref().and_then(read).map(Arc::new);
            present = given;
        }
        let Some(page) = &page else {
            if door.take().is_some() {
                say(&format!("port {OPEN_PORT} is closed"));
            }
            std::thread::sleep(INTERVAL);
            continue;
        };
        if door.is_none() {
            door = open();
        }
        let Some(door) = &door else {
            std::thread::sleep(INTERVAL);
            continue;
        };
        let end = Instant::now() + INTERVAL;
        while wait(door, end) {
            let Ok((stream, from)) = door.accept() else {
                break;
            };
            let who = neighbourhood(from.ip().to_canonical());
            let Some(seat) = crowd.enter(who) else {
                continue;
            };
            let (page, relay) = (Arc::clone(page), Arc::clone(relay));
            // Without room for another thread, only this connection fails.
            let _ = std::thread::Builder::new().spawn(move || {
                // Somebody who leaves early only harms themselves.
                let _ = receive(stream, &page, &relay, who);
                drop(seat);
            });
        }
    }
}

fn read(given: &[u8]) -> Option<Page> {
    let read = serde_json::from_slice::<Given>(given);
    let page = read.map_err(|error| error.to_string()).and_then(|given| {
        let key = PageKey::new(&given.certificate, &given.key);
        Ok(Page {
            origin: open_origin(&given.name),
            key: key.map_err(|failure| failure.to_string())?,
        })
    });
    page.inspect_err(|error| say(&format!("the certificate cannot be used, {error}")))
        .ok()
}

/// On all addresses of the server, of both kinds if it has both.
fn open() -> Option<TcpListener> {
    let both = TcpListener::bind(SocketAddr::from((Ipv6Addr::UNSPECIFIED, OPEN_PORT)));
    let opened = both
        .or_else(|error| match error.kind() {
            io::ErrorKind::AddrInUse => Err(error),
            _ => TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, OPEN_PORT))),
        })
        .and_then(|door| door.set_nonblocking(true).map(|()| door));
    match opened {
        Ok(door) => {
            say(&format!("ready at port {OPEN_PORT} for everybody"));
            Some(door)
        }
        Err(error) => {
            say(&format!("cannot use port {OPEN_PORT} yet, {error}"));
            None
        }
    }
}

/// Waits for the next connection, until the time is over.
fn wait(door: &TcpListener, end: Instant) -> bool {
    let left = end.saturating_duration_since(Instant::now());
    let Ok(limit) = Timespec::try_from(left) else {
        return false;
    };
    let ready = poll(&mut [PollFd::new(door, PollFlags::IN)], Some(&limit));
    !left.is_zero() && matches!(ready, Ok(1..))
}

/// Everybody has countless IPv6 addresses, but usually within one network.
fn neighbourhood(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(_) => address,
        IpAddr::V6(long) => IpAddr::V6(Ipv6Addr::from(u128::from(long) >> 64 << 64)),
    }
}

fn receive(stream: TcpStream, page: &Page, relay: &Relay, who: IpAddr) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let mut line = Timed::new(stream);
    if line.is_encrypted()? {
        if let Ok(line) = page.key.receive(line) {
            serve(line, &page.origin, relay, who);
        }
        return Ok(());
    }
    // Whoever leaves out https:// is sent there, and learns nothing else.
    let _ = Request::read(&mut line);
    write!(
        line,
        "HTTP/1.1 301 .\r\nLocation: {}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        page.origin
    )
}
