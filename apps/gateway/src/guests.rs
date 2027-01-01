//! Cubes that want to go out.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::num::NonZeroU16;
use std::os::unix::net::UnixStream;

use qf_capability::is_private;
use qf_desk::Desk;
use qf_flow::gate::{Outcome, Wish, hear, reply};
use qf_flow::{Outside, Rights, Stop, Ticket, carry, dial_out, dns};
use qf_service::uptime;
use qf_types::{ErrorCode, Failure, Id};

use crate::lookup::look_up;
use crate::memory::Memory;

/// So many names are looked up again at most.
const SEARCHED: usize = 32;

/// Checks who is calling and fulfils their wish, if they may have it.
pub fn receive(desk: &Desk, memory: &Memory, socket: UnixStream) {
    let Some(guest) = qf_desk::receive(desk, socket) else {
        return;
    };
    let from = guest.connection.from.clone();
    let heard = guest.welcome().and_then(|(channel, ticket, stop)| {
        let (channel, wish) = hear(channel, &stop)?;
        Ok((channel, ticket, stop, wish))
    });
    let (channel, ticket, stop, wish) = match heard {
        Ok(heard) => heard,
        Err(failure) => return desk.refused(format!("failed   {from}: {failure}")),
    };
    let to = match wish {
        Wish::Ask(question) => {
            let outcome = answer(desk, memory, &from, &question).unwrap_or_else(refusal);
            // If the Cube has gone in the meantime, nobody misses the answer.
            let _ = reply(channel, &stop, &outcome);
            return;
        }
        Wish::Connect(to) => to,
    };
    let names = known_names(desk, memory, &from, to);
    let place = describe(to, &names);
    let text = format!("{from} -> {place}");
    let opened = connect(desk, &ticket, &from, to, names.clone(), &stop);
    let app = match opened {
        Ok(app) => app,
        Err(failure) => {
            desk.refused(format!("refused  {text}: {failure}"));
            let _ = reply(channel, &stop, &refusal(failure));
            return;
        }
    };
    // A program may use an address for as long as it works.
    memory.remember(&from, to.ip(), &names);
    let channel = match reply(channel, &stop, &Outcome::Open(place)) {
        Ok(channel) => channel,
        Err(failure) => return desk.refused(format!("failed   {text}: {failure}")),
    };
    desk.note(format!("opened   {text}"));
    let (mut amount, result) = carry(app, channel, &stop);
    drop(ticket);
    // Seen from the Cube, as everywhere.
    std::mem::swap(&mut amount.sent, &mut amount.received);
    desk.note_end(&text, amount, result);
}

/// The names for which this Cube got the address. A program that asked an earlier
/// gateway does not ask again, so its permitted names are looked up once more.
fn known_names(desk: &Desk, memory: &Memory, from: &Id, to: SocketAddr) -> Vec<String> {
    let names = memory.names(from, to.ip());
    let Some(rights) = uptime().and_then(|now| desk.book.rights(now)).ok() else {
        return names;
    };
    if rights.may_go(from, to, &names) || !memory.may_search(from) {
        return names;
    }
    for name in rights.names_for(from).into_iter().take(SEARCHED) {
        let message = dns::question(&name, to.is_ipv6());
        let Some(Ok(question)) = dns::read(&message) else {
            continue;
        };
        let answer = look_up(&question).unwrap_or_default();
        if dns::addresses(&answer).contains(&to.ip()) {
            memory.remember(from, to.ip(), &[name]);
        }
    }
    memory.names(from, to.ip())
}

fn connect(
    desk: &Desk,
    ticket: &Ticket,
    from: &Id,
    to: SocketAddr,
    names: Vec<String>,
    stop: &Stop,
) -> Result<std::net::TcpStream, Failure> {
    // First the rules, so that nobody learns anything about this server.
    ticket.leads(Outside::To(to, names)).map_err(|failure| {
        if failure.code() != ErrorCode::Denied || !is_private(to.ip()) {
            return failure;
        }
        let text = "an address of a private network has to be allowed itself";
        Failure::new(ErrorCode::Denied, text)
    })?;
    let rights = desk.book.rights(uptime()?)?;
    if is_own(to.ip()) && !is_open(&rights, to) && !rights.names_exactly(from, to) {
        let text = "this is the server itself";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    dial_out(to, stop)
}

/// Whether the address belongs to this server. The system would then use the same
/// one as the address of the caller. Nothing is sent for this.
fn is_own(to: IpAddr) -> bool {
    // Without a way there, the connection fails anyway.
    way(to).is_ok_and(|local| local == to)
}

/// The address this server would use as its own on the way to another one.
fn way(to: IpAddr) -> std::io::Result<IpAddr> {
    let any: IpAddr = if to.is_ipv4() {
        Ipv4Addr::UNSPECIFIED.into()
    } else {
        Ipv6Addr::UNSPECIFIED.into()
    };
    let socket = UdpSocket::bind((any, 0))?;
    socket.connect((to, 53))?;
    Ok(socket.local_addr()?.ip())
}

/// Whether anybody on the internet can reach this port of the server.
fn is_open(rights: &Rights, to: SocketAddr) -> bool {
    let port = NonZeroU16::new(to.port());
    rights
        .entries()
        .iter()
        .any(|entry| Some(entry.port) == port)
}

fn answer(desk: &Desk, memory: &Memory, from: &Id, message: &[u8]) -> Result<Outcome, Failure> {
    let Some(Ok(question)) = dns::read(message) else {
        return Err(Failure::new(ErrorCode::Invalid, "this is no question"));
    };
    let name = std::slice::from_ref(&question.name);
    if !desk.book.rights(uptime()?)?.may_ask(from, &question.name) {
        return Err(Failure::new(ErrorCode::Denied, "not allowed"));
    }
    let answer = look_up(&question)?;
    let addresses = dns::addresses(&answer);
    // A server without IPv6 does not get to such an address. Programs should use the
    // other one at once.
    if question.is_long() && !addresses.iter().any(|address| way(*address).is_ok()) {
        return Ok(Outcome::Answer(question.nothing()));
    }
    for address in addresses {
        memory.remember(from, address, name);
    }
    Ok(Outcome::Answer(answer))
}

fn describe(to: SocketAddr, names: &[String]) -> String {
    names
        .first()
        .map_or_else(|| to.to_string(), |name| format!("{name} ({to})"))
}

fn refusal(failure: Failure) -> Outcome {
    if failure.code() == ErrorCode::Denied || failure.is_missing_function() {
        Outcome::Denied(failure.to_string())
    } else {
        Outcome::Failed(failure.to_string())
    }
}
