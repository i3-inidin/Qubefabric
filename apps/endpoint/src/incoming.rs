//! Connections that others open, other Cubes or visitors from the internet.

use std::net::SocketAddrV4;
use std::os::unix::net::UnixStream;

use qf_desk::Desk;
use qf_flow::greeting::Guest;
use qf_flow::{OWN_ADDRESS, carry, dial};
use qf_types::{ErrorCode, Failure};

/// Checks who is calling, and only then opens a connection to the program in
/// the Cube.
pub fn receive(desk: &Desk, socket: UnixStream) {
    if let Some(guest) = qf_desk::receive(desk, socket) {
        admit(desk, guest);
    }
}

fn admit(desk: &Desk, guest: Guest) {
    let connection = guest.connection.clone();
    let run = guest.identity.binding().generation.get();
    // The program sees every service under an address of its own.
    let address = desk.names().address(&connection.from);
    let address = address.ok_or_else(|| Failure::new(ErrorCode::Exhausted, "too many services"));
    let to = SocketAddrV4::new(OWN_ADDRESS, connection.port.get());
    let app = address.and_then(|from| dial(SocketAddrV4::new(from, 0), to, guest.stop()));
    let app = match app {
        Ok(app) => app,
        Err(failure) => {
            desk.refused(format!("failed   {connection}: {failure}"));
            return guest.refuse("its application does not accept connections there");
        }
    };
    let (channel, ticket, stop) = match guest.welcome() {
        Ok(open) => open,
        Err(failure) => return desk.refused(format!("failed   {connection}: {failure}")),
    };
    desk.note(format!(
        "opened   {connection}, encrypted from run {run} of {}",
        connection.from
    ));
    let (amount, result) = carry(app, channel, &stop);
    drop(ticket);
    desk.note_end(&connection.to_string(), amount, result);
}
