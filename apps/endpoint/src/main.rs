//! `qf-endpoint`, the only way in and out of a Cube.
//!
//! Every run has one of its own. It works in the network of the Cube, but
//! belongs to the server: another user number, other processes, no rights. The
//! program in the Cube can neither see nor change it.
//!
//! It starts without any permission. The supervisor of the run hands it new ones
//! every minute, and it ends together with the supervisor.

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
use std::time::Duration;

use desk::Desk;
use qf_crypto::ChannelKey;
use qf_flow::link::{Ear, Event, Order};
use qf_flow::{MOST, NAMES_PORT, Rights, TAKEOVER_PORT};
use qf_service::{enter, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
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
    let questions = UdpSocket::bind((Ipv4Addr::LOCALHOST, NAMES_PORT))
        .or_fail(ErrorCode::Unavailable, what)?;
    let ear = link.try_clone().or_fail(ErrorCode::Unavailable, "link")?;
    let desk = Arc::new(Desk::new(ChannelKey::generate()?, link));
    work(&desk, guests, applications, questions);
    desk.tell(&Event::Ready(desk.key.public().as_raw().to_vec()))?;
    obey(&desk, &mut Ear::new(ear))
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
    guests: UnixListener,
    applications: TcpListener,
    questions: UdpSocket,
) {
    let at = Arc::clone(desk);
    std::thread::spawn(move || desk::serve(&at, || Ok(applications.accept()?.0), outgoing::open));
    let at = Arc::clone(desk);
    std::thread::spawn(move || desk::serve(&at, || Ok(guests.accept()?.0), incoming::receive));
    let at = Arc::clone(desk);
    std::thread::spawn(move || names::answer(&at, &questions));
    let at = Arc::clone(desk);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // Whatever goes wrong here, there must be no connection left that
            // nobody permits any more.
            if uptime().and_then(|now| at.book.expire(now)).is_err() {
                std::process::exit(1);
            }
        }
    });
}

/// Does what the supervisor says, until it is gone.
fn obey(desk: &Desk, ear: &mut Ear) -> Result<(), Failure> {
    loop {
        match ear.hear()? {
            Order::Renew(passport) => {
                let now = uptime()?;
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
            Order::Finish => {
                let _ = desk.book.wait_empty(LAST_DATA);
                return Ok(());
            }
        }
    }
}
