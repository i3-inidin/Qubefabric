//! `qf-gateway`, the only way between Cubes and the internet.
//!
//! For Cubes it is an endpoint like any other, with an identity of its own and
//! the name `internet`. It works in the network of the server, with a user number
//! of its own and a single right: opening ports below 1024.
//!
//! - **Out:** a Cube says which address it wants. The gateway looks up whether
//!   the Cube may go there and carries the data. It also asks for the addresses
//!   of names, and remembers which Cube got which address for which name.
//! - **In:** the gateway listens at the ports that are open and takes visitors to
//!   the Cube behind them.
//!
//! It never looks into the data. Private networks are only reached through a rule
//! that names their addresses, and this server itself through its open ports or a
//! rule for exactly one address and port.
//!
//! It starts without any permission. Its supervisor hands it new ones every
//! minute, and it ends together with the supervisor.

mod doors;
mod guests;
mod lookup;
mod memory;
mod proxy;
mod visitors;

use std::io::Write;
use std::os::unix::net::UnixListener;
use std::process::ExitCode;
use std::sync::Arc;

use doors::Doors;
use memory::Memory;
use qf_desk::{Crowd, Desk, Place, finish, obey, open, serve, watch};
use qf_flow::WITH_INTERNET;
use qf_flow::link::Event;
use qf_types::Failure;
use rustix::net::sockopt::socket_peercred;

/// Most connections in one direction.
const MOST: usize = 2048;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-gateway: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Failure> {
    let Place {
        desk,
        guests,
        mut ear,
    } = open(2 * MOST, WITH_INTERNET)?;
    let cubes = Crowd::new(MOST, WITH_INTERNET);
    receive(&desk, &cubes, guests);
    watch(&desk);
    let doors = Doors::new(&desk, MOST);
    desk.tell(&Event::Ready(desk.key.public().as_raw().to_vec()))?;
    obey(&desk, &mut ear, |rights| doors.settle(rights.entries()))?;
    doors.settle(&[]);
    finish(&desk, || cubes.is_empty());
    Ok(())
}

/// Receives the endpoints of Cubes.
fn receive(desk: &Arc<Desk>, cubes: &Arc<Crowd<u32>>, guests: UnixListener) {
    let (at, crowd) = (Arc::clone(desk), Arc::clone(cubes));
    let memory = Memory::default();
    let accept = move || {
        let accepted = guests.accept().and_then(|(guest, _)| {
            let who = socket_peercred(&guest)?.uid.as_raw();
            Ok((guest, who))
        });
        Some(accepted)
    };
    std::thread::spawn(move || {
        serve(&at, &crowd, accept, move |desk, socket| {
            guests::receive(desk, &memory, socket);
        });
    });
}
