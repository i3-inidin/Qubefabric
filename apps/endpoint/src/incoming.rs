//! Connections that other Cubes open.

use std::net::SocketAddrV4;
use std::os::unix::net::UnixStream;

use qf_flow::greeting::{Guest, Refusal};
use qf_flow::{OWN_ADDRESS, carry, dial, greeting};
use qf_service::{is_endpoint, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::sockopt::socket_peercred;

use crate::desk::Desk;

/// Checks who is calling, and only then opens a connection to the program in
/// the Cube.
pub fn receive(desk: &Desk, socket: UnixStream) {
    let guest = check(desk, socket);
    match guest {
        Ok(guest) => admit(desk, guest),
        Err(Refusal { connection, reason }) => {
            let wanted = connection.map_or_else(
                || "a caller without proof".to_owned(),
                |connection| connection.to_string(),
            );
            desk.refused(format!("refused  {wanted}: {reason}"));
        }
    }
}

fn check(desk: &Desk, socket: UnixStream) -> Result<Guest, Refusal> {
    let known = socket_peercred(&socket)
        .or_fail(ErrorCode::Unavailable, "caller")
        .and_then(|peer| {
            if is_endpoint(peer.uid.as_raw()) {
                return uptime();
            }
            let text = "this is no endpoint of a Cube";
            Err(Failure::new(ErrorCode::Denied, text))
        });
    match known {
        Ok(now) => greeting::receive(socket, &desk.key, &desk.book, now),
        Err(reason) => Err(Refusal {
            connection: None,
            reason,
        }),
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
    desk.note_end(&connection, amount, result);
}
