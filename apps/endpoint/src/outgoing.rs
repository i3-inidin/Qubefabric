//! Connections that the program in the Cube opens.

use std::net::{SocketAddr, SocketAddrV4, TcpStream};
use std::num::NonZeroU16;
use std::sync::Arc;

use qf_capability::{Connection, Port};
use qf_crypto::Channel;
use qf_desk::Desk;
use qf_flow::{
    Direction, RESOLVER, Rights, SERVICES, Stop, Talk, Ticket, carry, carry_talk, greeting, knock,
};
use qf_service::{meeting_place, uptime};
use qf_types::{ErrorCode, Failure};
use rustix::net::sockopt::{ip_original_dst, ipv6_original_dst};

use crate::internet;
use crate::names::Names;

/// An open channel to another endpoint.
pub struct Reached {
    pub channel: Channel,
    pub ticket: Ticket,
    pub stop: Arc<Stop>,
    /// Number of the run at the other end.
    pub run: u64,
}

/// Finds out where the program wants to go and takes its data there. If that is
/// not possible, the program gets an error.
pub fn open(desk: &Desk, names: &Names, app: TcpStream) {
    // The kernel remembers the address the program really used.
    let wanted = match app.local_addr() {
        Ok(SocketAddr::V4(_)) => ip_original_dst(&app).ok(),
        // Only the internet has such addresses. Cubes do not.
        Ok(SocketAddr::V6(_)) => match ipv6_original_dst(&app) {
            Ok(wanted) => return internet::open(desk, app, wanted.into()),
            Err(_) => None,
        },
        Err(_) => None,
    };
    let Some(wanted) = wanted else {
        return desk.refused("refused  a connection to an unknown address".to_owned());
    };
    if wanted == SocketAddrV4::new(RESOLVER, 53) {
        // It ends when the program has no more questions.
        let _ = names.converse(app);
    } else if wanted.ip().octets()[..2] == SERVICES.octets()[..2] {
        to_cube(desk, app, wanted);
    } else {
        internet::open(desk, app, wanted.into());
    }
}

fn to_cube(desk: &Desk, app: TcpStream, wanted: SocketAddrV4) {
    let Some(connection) = wish(desk, wanted, false) else {
        return;
    };
    let text = connection.to_string();
    match reach(desk, &connection) {
        Ok(Reached {
            channel,
            ticket,
            stop,
            run,
        }) => {
            desk.note(format!(
                "opened   {text}, encrypted to run {run} of {}",
                connection.to
            ));
            let (amount, result) = carry(app, channel, &stop);
            drop(ticket);
            desk.note_end(&text, amount, result);
        }
        Err(failure) => desk.refused(format!("refused  {text}: {failure}")),
    }
}

/// What the program wants from the Cube with this address. If that is nothing that
/// could be, it is noted.
fn wish(desk: &Desk, wanted: SocketAddrV4, udp: bool) -> Option<Connection> {
    let to = desk.names().name(*wanted.ip()).cloned();
    let (Some(to), Some(number)) = (to, NonZeroU16::new(wanted.port())) else {
        // An address nobody asked the name of. It leads nowhere.
        desk.refused("refused  a connection to an unknown address".to_owned());
        return None;
    };
    let port = Port::new(number, udp);
    match rights(desk) {
        Ok(rights) => {
            let from = rights.service().clone();
            Some(Connection { from, to, port })
        }
        Err(failure) => {
            desk.refused(format!("refused  a connection to {to}:{port}: {failure}"));
            None
        }
    }
}

/// Takes a conversation in single parcels (UDP) to where the program wants.
pub fn speak(desk: &Desk, talk: Talk) {
    let wanted = match talk.to {
        SocketAddr::V4(wanted) if wanted.ip().octets()[..2] == SERVICES.octets()[..2] => wanted,
        _ => return internet::speak(desk, talk),
    };
    let Some(connection) = wish(desk, wanted, true) else {
        return talk.rest();
    };
    match reach(desk, &connection) {
        Ok(reached) => {
            let (run, to) = (reached.run, &connection.to);
            desk.note(format!(
                "opened   {connection}, encrypted to run {run} of {to}"
            ));
            let (amount, result) = carry_talk(&talk, reached.channel, &reached.stop);
            drop(reached.ticket);
            desk.note_end(&connection.to_string(), amount, result);
        }
        Err(failure) => {
            desk.refused(format!("refused  {connection}: {failure}"));
            talk.rest();
        }
    }
}

/// The permissions in force.
pub fn rights(desk: &Desk) -> Result<Arc<Rights>, Failure> {
    uptime().and_then(|now| desk.book.rights(now))
}

/// Opens a protected channel to the other endpoint.
pub fn reach(desk: &Desk, connection: &Connection) -> Result<Reached, Failure> {
    let stop = Arc::new(Stop::new()?);
    let now = uptime()?;
    let ticket = desk.book.enter(connection, Direction::Out, &stop, now)?;
    let rights = desk.book.rights(now)?;
    let text = if connection.to.is_internet() {
        "the gateway to the internet is not running".to_owned()
    } else {
        format!("{} is not running", connection.to)
    };
    let socket = knock(&meeting_place(&connection.to))
        .map_err(|_| Failure::new(ErrorCode::Unavailable, text))?;
    let (channel, peer) = greeting::call(socket, &desk.key, &rights, connection, &stop, now)?;
    Ok(Reached {
        channel,
        ticket,
        stop,
        run: peer.binding().generation.get(),
    })
}
