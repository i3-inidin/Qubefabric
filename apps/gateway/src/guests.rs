//! Cubes that want to go out.

use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::num::NonZeroU16;
use std::os::unix::net::UnixStream;

use qf_capability::is_public;
use qf_desk::Desk;
use qf_flow::gate::{Outcome, Wish, hear, reply};
use qf_flow::{Outside, Rights, Stop, Ticket, carry, dial_out, dns};
use qf_service::uptime;
use qf_types::{ErrorCode, Failure, Id};

use crate::lookup::look_up;
use crate::memory::Memory;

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
    let names = memory.names(&from, *to.ip());
    let place = describe(to, &names);
    let text = format!("{from} -> {place}");
    let opened = connect(desk, &ticket, to, names.clone(), &stop);
    let app = match opened {
        Ok(app) => app,
        Err(failure) => {
            desk.refused(format!("refused  {text}: {failure}"));
            let _ = reply(channel, &stop, &refusal(failure));
            return;
        }
    };
    // A program may use an address for as long as it works.
    memory.remember(&from, *to.ip(), &names);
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

fn connect(
    desk: &Desk,
    ticket: &Ticket,
    to: SocketAddrV4,
    names: Vec<String>,
    stop: &Stop,
) -> Result<std::net::TcpStream, Failure> {
    // First the rules, so that nobody learns anything about this server.
    ticket.leads(Outside::To(to, names))?;
    if !is_public(*to.ip()) {
        return Err(Failure::not_available_yet("a private network as a target"));
    }
    if is_own(to) && !is_open(&*desk.book.rights(uptime()?)?, to) {
        let text = "this is the server itself";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    dial_out(to, stop)
}

/// Whether the address belongs to this server. The system would then use the same
/// one as the address of the caller. Nothing is sent for this.
fn is_own(to: SocketAddrV4) -> bool {
    let local = UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect(to)?;
        socket.local_addr()
    });
    match local {
        Ok(SocketAddr::V4(local)) => local.ip() == to.ip(),
        // Without a way there, the connection fails anyway.
        _ => false,
    }
}

/// Whether anybody on the internet can reach this port of the server.
fn is_open(rights: &Rights, to: SocketAddrV4) -> bool {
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
    for address in dns::addresses(&answer) {
        memory.remember(from, address, name);
    }
    Ok(Outcome::Answer(answer))
}

fn describe(to: SocketAddrV4, names: &[String]) -> String {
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
