//! Visitors from the internet.

use std::net::TcpStream;
use std::sync::Arc;

use qf_capability::{Connection, Entry, Port};
use qf_crypto::Channel;
use qf_desk::Desk;
use qf_flow::{
    Direction, Outside, Stop, Talk, Ticket, carry_after, carry_talk, doubt, greeting, keep_alive,
    knock,
};
use qf_service::{meeting_place, uptime};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::proxy::introduce;

/// Takes a visitor at this port to the Cube behind it.
pub fn receive(desk: &Desk, port: Port, visitor: TcpStream) {
    // Only a regular end looks like one.
    let from = doubt(&visitor)
        .and_then(|()| keep_alive(&visitor))
        .and_then(|()| {
            visitor
                .peer_addr()
                .or_fail(ErrorCode::Unavailable, "visitor")
        });
    // They have gone already.
    let Ok(from) = from else { return };
    let address = from.ip().to_canonical();
    if let Err(failure) = guide(desk, port, visitor, &address.to_string()) {
        let text = format!("refused  a visitor from {address} at port {port}: {failure}");
        desk.refused(text);
    }
}

/// Takes a visitor who sends single parcels (UDP) to the Cube behind this port.
pub fn converse(desk: &Desk, port: Port, talk: Talk) {
    let from = talk.from.ip();
    match reach(desk, port) {
        Ok(Reached {
            entry,
            channel,
            ticket,
            stop,
        }) => {
            let text = format!("port {port} -> {}:{}, visitor {from}", entry.cube, entry.at);
            desk.note(format!("opened   {text}"));
            let (amount, result) = carry_talk(&talk, channel, &stop);
            drop(ticket);
            desk.note_end(&text, amount, result);
        }
        Err(failure) => {
            desk.refused(format!(
                "refused  a visitor from {from} at port {port}: {failure}"
            ));
            talk.rest();
        }
    }
}

/// An open way to the Cube behind a port.
struct Reached {
    entry: Entry,
    channel: Channel,
    ticket: Ticket,
    stop: Arc<Stop>,
}

fn reach(desk: &Desk, port: Port) -> Result<Reached, Failure> {
    let now = uptime()?;
    let rights = desk.book.rights(now)?;
    let entry = rights.entries().iter().find(|entry| entry.port == port);
    let closed = || Failure::new(ErrorCode::Denied, "it has just been closed");
    let entry = entry.ok_or_else(closed)?.clone();
    let connection = Connection::inward(entry.cube.clone(), entry.inside());
    let stop = Arc::new(Stop::new()?);
    let ticket = desk.book.enter(&connection, Direction::Out, &stop, now)?;
    ticket.leads(Outside::Through(port))?;
    let socket = knock(&meeting_place(&entry.cube)).map_err(|_| {
        let text = format!("{} is not running", entry.cube);
        Failure::new(ErrorCode::Unavailable, text)
    })?;
    let (channel, _) = greeting::call(socket, &desk.key, &rights, &connection, &stop, now)?;
    Ok(Reached {
        entry,
        channel,
        ticket,
        stop,
    })
}

fn guide(desk: &Desk, port: Port, visitor: TcpStream, from: &str) -> Result<(), Failure> {
    let Reached {
        entry,
        channel,
        ticket,
        stop,
    } = reach(desk, port)?;
    let first = if entry.proxy_protocol {
        let what = "visitor";
        let here = visitor.local_addr().or_fail(ErrorCode::Unavailable, what)?;
        let there = visitor.peer_addr().or_fail(ErrorCode::Unavailable, what)?;
        introduce(there, here)
    } else {
        Vec::new()
    };
    let text = format!("port {port} -> {}:{}, visitor {from}", entry.cube, entry.at);
    desk.note(format!("opened   {text}"));
    let (amount, result) = carry_after(&first, visitor, channel, &stop);
    drop(ticket);
    desk.note_end(&text, amount, result);
    Ok(())
}
