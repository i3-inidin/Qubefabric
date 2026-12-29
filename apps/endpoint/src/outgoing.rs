//! Connections that the program in the Cube opens.

use std::net::TcpStream;
use std::num::NonZeroU16;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use qf_capability::Connection;
use qf_crypto::Channel;
use qf_flow::{Direction, Stop, Ticket, carry, greeting, reset};
use qf_service::{meeting_place, uptime};
use qf_types::{ErrorCode, Failure, Id};
use rustix::net::sockopt::ip_original_dst;

use crate::desk::Desk;

/// Finds out where the program wants to go and takes its data there. If that is
/// not possible, its connection is reset.
pub fn open(desk: &Desk, app: TcpStream) {
    let Some((to, port)) = target(desk, &app) else {
        // An address nobody asked the name of. It leads nowhere.
        desk.note("refused  a connection to an unknown address".to_owned());
        return reset(app);
    };
    let from = match uptime().and_then(|now| desk.book.rights(now)) {
        Ok(rights) => rights.service().clone(),
        Err(failure) => {
            desk.note(format!("refused  a connection to {to}:{port}: {failure}"));
            return reset(app);
        }
    };
    let connection = Connection { from, to, port };
    match reach(desk, &connection) {
        Ok((channel, ticket, stop)) => {
            let (amount, result) = carry(app, channel, &stop);
            drop(ticket);
            desk.note_end(&connection, amount, result);
        }
        Err(failure) => {
            desk.note(format!("refused  {connection}: {failure}"));
            reset(app);
        }
    }
}

/// Opens a protected channel to the other endpoint.
fn reach(desk: &Desk, connection: &Connection) -> Result<(Channel, Ticket, Arc<Stop>), Failure> {
    let stop = Arc::new(Stop::new()?);
    let now = uptime()?;
    let ticket = desk.book.enter(connection, Direction::Out, &stop, now)?;
    let rights = desk.book.rights(now)?;
    let text = format!("{} is not running", connection.to);
    let socket = UnixStream::connect(meeting_place(&connection.to))
        .map_err(|_| Failure::new(ErrorCode::Unavailable, text))?;
    let (channel, peer) = greeting::call(socket, &desk.key, &rights, connection, &stop, now)?;
    let run = peer.binding().generation.get();
    desk.note(format!(
        "opened   {connection}, encrypted to run {run} of {}",
        connection.to
    ));
    Ok((channel, ticket, stop))
}

/// The kernel remembers the address the program really used.
fn target(desk: &Desk, app: &TcpStream) -> Option<(Id, NonZeroU16)> {
    let wanted = ip_original_dst(app).ok()?;
    let name = desk.names().name(*wanted.ip()).cloned()?;
    Some((name, NonZeroU16::new(wanted.port())?))
}
