//! `qf-endpoint`, the only way in and out of a Cube.
//!
//! Every run has one of its own. It works in the network of the Cube, but
//! belongs to the server: another user number, other processes, no rights. The
//! program in the Cube can neither see nor change it.
//!
//! It starts without any permission. The supervisor of the run hands it new ones
//! every minute, and it ends together with the supervisor.

mod incoming;
mod internet;
mod names;
mod outgoing;

use std::cell::RefCell;
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, UdpSocket};
use std::os::unix::net::UnixListener;
use std::process::ExitCode;
use std::sync::Arc;

use names::Names;
use qf_desk::{Crowd, Desk, Place, finish, obey, open, serve, watch};
use qf_flow::link::Event;
use qf_flow::{
    Hall, MOST, NAMES_PORT, PER_SERVICE, TAKEOVER_PORT, WITH_INTERNET, doubt, limit_pace,
};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::sockopt::socket_peercred;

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
    if let Some(pace) = std::env::args().nth(1) {
        limit_pace(
            pace.parse()
                .or_fail(ErrorCode::Invalid, "bytes per second")?,
        );
    }
    let Place {
        desk,
        guests,
        mut ear,
    } = open(MOST, PER_SERVICE)?;
    let halls = qf_desk::halls()?;
    let what = "cannot listen in the Cube";
    // Nothing of the program in the Cube runs yet, so these places are free.
    let applications = TcpListener::bind((Ipv4Addr::LOCALHOST, TAKEOVER_PORT))
        .or_fail(ErrorCode::Unavailable, what)?;
    let questions =
        UdpSocket::bind((Ipv4Addr::LOCALHOST, NAMES_PORT)).or_fail(ErrorCode::Unavailable, what)?;
    // The program in the Cube may use all places, but only takes them from itself.
    let own = Crowd::new(MOST, MOST);
    // Many visitors come through the one gateway. For Cubes, the book allows less.
    let others = Crowd::new(MOST, WITH_INTERNET);
    let names = Names::new(&desk);
    work(&desk, &names, &own, applications);
    // Without IPv6 in the kernel, no program gets this far with such an address.
    if let Ok(applications) = TcpListener::bind((Ipv6Addr::LOCALHOST, TAKEOVER_PORT)) {
        work(&desk, &names, &own, applications);
    }
    let talks = Crowd::new(MOST, MOST);
    for hall in halls {
        let hall = Hall::new(hall).or_fail(ErrorCode::Unavailable, what)?;
        converse(&desk, &talks, hall);
    }
    receive(&desk, &others, guests);
    watch(&desk);
    std::thread::spawn(move || names.answer(questions));
    desk.tell(&Event::Ready(desk.key.public().as_raw().to_vec()))?;
    obey(&desk, &mut ear, |_| Vec::new())?;
    finish(&desk, || own.is_empty() && others.is_empty());
    Ok(())
}

/// Takes over the connections of the program.
fn work(desk: &Arc<Desk>, names: &Arc<Names>, own: &Arc<Crowd<()>>, applications: TcpListener) {
    let (at, crowd, names) = (Arc::clone(desk), Arc::clone(own), Arc::clone(names));
    let accept = move || {
        let accepted = applications.accept().and_then(|(app, _)| {
            // Whatever happens to it from here on, only a regular end looks like one.
            doubt(&app).map_err(std::io::Error::other)?;
            Ok((app, ()))
        });
        Some(accepted)
    };
    std::thread::spawn(move || {
        serve(&at, &crowd, accept, move |desk, app| {
            outgoing::open(desk, &names, app);
        });
    });
}

/// Takes over the single parcels of the program.
fn converse(desk: &Arc<Desk>, talks: &Arc<Crowd<()>>, hall: Hall) {
    let (at, crowd) = (Arc::clone(desk), Arc::clone(talks));
    let hall = RefCell::new(hall);
    let accept = move || {
        loop {
            match hall.borrow_mut().receive() {
                Ok(None) => {}
                Ok(Some(talk)) => return Some(Ok((talk, ()))),
                Err(error) => return Some(Err(error)),
            }
        }
    };
    std::thread::spawn(move || serve(&at, &crowd, accept, outgoing::speak));
}

/// Receives the endpoints of others.
fn receive(desk: &Arc<Desk>, others: &Arc<Crowd<u32>>, guests: UnixListener) {
    let (at, crowd) = (Arc::clone(desk), Arc::clone(others));
    let accept = move || {
        let accepted = guests.accept().and_then(|(guest, _)| {
            let who = socket_peercred(&guest)?.uid.as_raw();
            Ok((guest, who))
        });
        Some(accepted)
    };
    std::thread::spawn(move || serve(&at, &crowd, accept, incoming::receive));
}
