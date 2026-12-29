//! `qf-web`, the service behind the web interface.
//!
//! It hands out the pages and passes on what browsers send to `qf-api`. It has
//! no rights, knows no keys and decides nothing: every message is signed in the
//! browser and checked by `qf-api`, exactly like those of the command line.
//!
//! Only programs on this server reach it. From another computer people come
//! through a tunnel of their own, so nothing new is open to the network.

mod files;
mod http;
mod relay;

use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use http::{Request, Response};
use qf_protocol::{ORIGIN, WEB_PORT};
use qf_service::enter;
use qf_types::Failure;
use relay::Relay;

/// More simultaneous connections are closed at once.
const MOST: usize = 64;
/// Pause before the port is tried again.
const PAUSE: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    // Nobody inside of the server talks to this service, so its socket is only
    // kept. It proves that `qf-host` started it.
    let _own = match enter() {
        Ok(listener) => listener,
        Err(failure) => {
            say(&failure.to_string());
            return ExitCode::FAILURE;
        }
    };
    let relay = Arc::new(Relay::default());
    let open = Arc::new(AtomicUsize::new(0));
    let addresses = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, WEB_PORT)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, WEB_PORT)),
    ];
    let threads = addresses.map(|address| {
        let (relay, open) = (Arc::clone(&relay), Arc::clone(&open));
        std::thread::spawn(move || listen(address, &relay, &open))
    });
    for thread in threads {
        let _ = thread.join();
    }
    ExitCode::FAILURE
}

fn say(text: &str) {
    let _ = writeln!(std::io::stderr(), "qf-web: {text}");
}

fn listen(address: SocketAddr, relay: &Arc<Relay>, open: &Arc<AtomicUsize>) {
    let mut said = false;
    let listener = loop {
        match TcpListener::bind(address) {
            Ok(listener) => break listener,
            Err(error) if !said => {
                said = true;
                say(&format!("cannot use {address} yet, {error}"));
            }
            Err(_) => {}
        }
        std::thread::sleep(PAUSE);
    };
    say(&format!("ready at {address}"));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if open.fetch_add(1, Ordering::Relaxed) >= MOST {
            open.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let (relay, open) = (Arc::clone(relay), Arc::clone(open));
        std::thread::spawn(move || {
            serve(&stream, &relay);
            open.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

/// One question and one answer per connection.
fn serve(stream: &TcpStream, relay: &Relay) {
    let response = match Request::read(stream) {
        Ok(request) => answer(&request, relay),
        Err(status) => Response::empty(status),
    };
    // Somebody who leaves early only harms themselves.
    let _ = response.write(stream);
}

fn answer(request: &Request, relay: &Relay) -> Response {
    // A page of somebody else whose name suddenly points to this computer must
    // not get anything.
    let host = ORIGIN.trim_start_matches("http://");
    if request.header("host") != Some(host) {
        return Response::empty(421);
    }
    if request.method == "GET" {
        return files::find(&request.path).unwrap_or_else(|| Response::empty(404));
    }
    let own_page = request.header("origin") == Some(ORIGIN)
        && request.header("content-type") == Some("application/json");
    if request.method != "POST" || !own_page {
        return Response::empty(403);
    }
    let result = match request.path.strip_prefix("/api/") {
        Some("open") => relay.open(),
        Some(path) => match path.strip_prefix("send/") {
            Some(channel) => relay.send(channel, &request.body),
            None => return Response::empty(404),
        },
        None => return Response::empty(404),
    };
    result.map_or_else(|failure| unavailable(&failure), Response::json)
}

fn unavailable(failure: &Failure) -> Response {
    let text = serde_json::json!({ "failed": failure.to_string() });
    Response {
        status: 502,
        ..Response::json(text.to_string().into_bytes())
    }
}
