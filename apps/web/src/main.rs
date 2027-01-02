//! `qf-web`, the service behind the web interface.
//!
//! It hands out the pages and passes on what browsers send to `qf-api`. It has
//! no rights, knows no keys and decides nothing: every message is signed in the
//! browser and checked by `qf-api`, exactly like those of the command line.
//!
//! Programs on this server always reach it, so from another computer people can come
//! through a tunnel. If the server has a name on the internet, it is open there as
//! well, see `open.rs`.

mod files;
mod http;
mod line;
mod open;
mod relay;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use http::{Request, Response, SILENCE};
use line::{Line, Timed};
use qf_desk::Crowd;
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
    // Places of its own: however many come from the internet, a tunnel still works.
    let crowd = Crowd::new(MOST, MOST);
    let addresses = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, WEB_PORT)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, WEB_PORT)),
    ];
    let threads = addresses.map(|address| {
        let (relay, crowd) = (Arc::clone(&relay), Arc::clone(&crowd));
        std::thread::spawn(move || listen(address, &relay, &crowd))
    });
    std::thread::spawn(move || open::keep(&relay));
    for thread in threads {
        let _ = thread.join();
    }
    ExitCode::FAILURE
}

fn say(text: &str) {
    let _ = writeln!(std::io::stderr(), "qf-web: {text}");
}

fn listen(address: SocketAddr, relay: &Arc<Relay>, crowd: &Arc<Crowd<IpAddr>>) {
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
        let who = address.ip();
        let Some(seat) = crowd.enter(who) else {
            continue;
        };
        let relay = Arc::clone(relay);
        std::thread::spawn(move || {
            serve(Timed::new(stream), ORIGIN, &relay, who);
            drop(seat);
        });
    }
}

/// Answers one question after the other, for the page at this address. Opening a line
/// takes longer than most answers, so browsers keep it for a while.
fn serve(mut line: impl Line, origin: &str, relay: &Relay, who: IpAddr) {
    loop {
        let (response, stays) = match Request::read(&mut line) {
            Ok(request) => (answer(&request, origin, relay, who), request.stays()),
            Err(SILENCE) => return,
            Err(status) => (Response::empty(status), false),
        };
        line.renew();
        // Somebody who leaves early only harms themselves.
        if response.write(&mut line, stays).is_err() || !stays {
            return;
        }
        line.renew();
    }
}

fn answer(request: &Request, origin: &str, relay: &Relay, who: IpAddr) -> Response {
    // A page of somebody else whose name suddenly points to this computer must
    // not get anything.
    let host = origin.split_once("://").map(|(_, host)| host);
    if request.header("host") != host {
        return Response::empty(421);
    }
    if request.method == "GET" {
        // What follows is only read by the page.
        let path = request.path.split('?').next().unwrap_or_default();
        return files::find(path).unwrap_or_else(|| Response::empty(404));
    }
    let own_page = request.header("origin") == Some(origin)
        && request.header("content-type") == Some("application/json");
    if request.method != "POST" || !own_page {
        return Response::empty(403);
    }
    let result = match request.path.strip_prefix("/api/") {
        Some("open") => relay.open(who),
        Some(path) => match path.strip_prefix("send/") {
            Some(channel) => match relay.send(channel, &request.body) {
                // The page opens another channel then.
                Ok(None) => return Response::empty(410),
                Ok(Some(reply)) => Ok(reply),
                Err(failure) => Err(failure),
            },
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
