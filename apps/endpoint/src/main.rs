//! `qf-endpoint`, the only way in and out of a Cube.
//!
//! Every run has one of its own. It works in the network of the Cube, but
//! belongs to the server: another user number, other processes, no rights. The
//! program in the Cube can neither see nor change it.
//!
//! It starts without any permission. The supervisor of the run hands it new ones
//! every minute, and it ends together with the supervisor.

mod crowd;
mod desk;
mod incoming;
mod names;
mod outgoing;

use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crowd::{Crowd, serve};
use desk::Desk;
use qf_crypto::ChannelKey;
use qf_flow::link::{Ear, Event, ORDERS, Order};
use qf_flow::{MOST, NAMES_PORT, PER_SERVICE, Rights, TAKEOVER_PORT, doubt};
use qf_service::{enter, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::sockopt::socket_peercred;
use rustix::process::{Resource, Rlimit, setrlimit};

/// How long data on its way may take once the program in the Cube has ended.
const LAST_DATA: Duration = Duration::from_secs(3);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-endpoint: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Failure> {
    let guests = enter()?;
    let link = link()?;
    limit()?;
    let what = "cannot listen in the Cube";
    // Nothing of the program in the Cube runs yet, so these places are free.
    let applications = TcpListener::bind((Ipv4Addr::LOCALHOST, TAKEOVER_PORT))
        .or_fail(ErrorCode::Unavailable, what)?;
    let questions =
        UdpSocket::bind((Ipv4Addr::LOCALHOST, NAMES_PORT)).or_fail(ErrorCode::Unavailable, what)?;
    let ear = link.try_clone().or_fail(ErrorCode::Unavailable, "link")?;
    let desk = Arc::new(Desk::new(ChannelKey::generate()?, link));
    // The program in the Cube may use all places, but only takes them from itself.
    let (own, others) = (Crowd::new(MOST), Crowd::new(PER_SERVICE));
    work(&desk, &own, &others, guests, applications);
    let at = Arc::clone(&desk);
    std::thread::spawn(move || names::answer(&at, &questions));
    desk.tell(&Event::Ready(desk.key.public().as_raw().to_vec()))?;
    obey(&desk, &mut Ear::new(ear, ORDERS))?;
    finish(&desk, &own, &others);
    Ok(())
}

/// The connection to the supervisor comes as standard output.
fn link() -> Result<UnixStream, Failure> {
    let what = "please use qf";
    let output = std::io::stdout().as_fd().try_clone_to_owned();
    let link = UnixStream::from(output.or_fail(ErrorCode::Invalid, what)?);
    link.peer_addr().or_fail(ErrorCode::Invalid, what)?;
    Ok(link)
}

/// Enough for all permitted connections, and not more than that.
fn limit() -> Result<(), Failure> {
    // Two sockets and a signal for each, once more for those still greeting.
    let files = 6 * MOST as u64 + 64;
    for (resource, most) in [(Resource::Nofile, files), (Resource::Core, 0)] {
        let limit = Rlimit {
            current: Some(most),
            maximum: Some(most),
        };
        setrlimit(resource, limit).or_fail(ErrorCode::Unavailable, "cannot set limits")?;
    }
    Ok(())
}

fn work(
    desk: &Arc<Desk>,
    own: &Arc<Crowd>,
    others: &Arc<Crowd>,
    guests: UnixListener,
    applications: TcpListener,
) {
    let (at, crowd) = (Arc::clone(desk), Arc::clone(own));
    let accept = move || {
        let app = applications.accept()?.0;
        // Whatever happens to it from here on, only a regular end looks like one.
        doubt(&app).map_err(std::io::Error::other)?;
        Ok((app, 0))
    };
    std::thread::spawn(move || serve(&at, &crowd, accept, outgoing::open));
    let (at, crowd) = (Arc::clone(desk), Arc::clone(others));
    let accept = move || {
        let guest = guests.accept()?.0;
        let who = socket_peercred(&guest)?.uid.as_raw();
        Ok((guest, who))
    };
    std::thread::spawn(move || serve(&at, &crowd, accept, incoming::receive));
    let at = Arc::clone(desk);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // Whatever goes wrong here, there must be no connection left that
            // nobody permits any more.
            if uptime().and_then(|now| at.book.expire(now)).is_err() {
                std::process::exit(1);
            }
            at.sum_up();
        }
    });
}

/// Does what the supervisor says, until the program in the Cube has ended.
fn obey(desk: &Desk, ear: &mut Ear) -> Result<(), Failure> {
    loop {
        match ear.hear()? {
            Order::Renew { passport, names } => {
                let now = uptime()?;
                *desk.names() = names;
                let renewed = Rights::read(*passport, desk.key.public(), now).and_then(|rights| {
                    let revision = rights.revision();
                    let ended = desk.book.renew(rights, now)?;
                    Ok(Event::Renewed { revision, ended })
                });
                match renewed {
                    Ok(event) => desk.tell(&event)?,
                    Err(failure) => {
                        desk.tell(&Event::Rejected(failure.to_string()))?;
                        return Err(failure);
                    }
                }
            }
            Order::Finish => return Ok(()),
        }
    }
}

/// Lets data arrive that is still on its way.
fn finish(desk: &Desk, own: &Crowd, others: &Crowd) {
    let deadline = Instant::now() + LAST_DATA;
    // The program may have opened a connection in its very last moment.
    std::thread::sleep(Duration::from_millis(50));
    while !(own.is_empty() && others.is_empty() && desk.book.is_empty()) {
        if Instant::now() > deadline {
            desk.note("ended    connections were still open when the program ended".to_owned());
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
