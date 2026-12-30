//! Visitors from the internet.

use std::net::TcpStream;
use std::num::NonZeroU16;
use std::sync::Arc;

use qf_capability::{Connection, Entry};
use qf_desk::Desk;
use qf_flow::{Direction, Outside, Stop, carry_after, doubt, greeting, keep_alive, knock};
use qf_service::{meeting_place, uptime};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::proxy::introduce;

/// Takes a visitor at this port to the Cube behind it.
pub fn receive(desk: &Desk, port: NonZeroU16, visitor: TcpStream) {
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

fn guide(desk: &Desk, port: NonZeroU16, visitor: TcpStream, from: &str) -> Result<(), Failure> {
    let now = uptime()?;
    let rights = desk.book.rights(now)?;
    let entry = rights.entries().iter().find(|entry| entry.port == port);
    let Entry {
        cube,
        at,
        proxy_protocol,
        ..
    } = entry.ok_or_else(|| Failure::new(ErrorCode::Denied, "it has just been closed"))?;
    let connection = Connection::inward(cube.clone(), *at);
    let stop = Arc::new(Stop::new()?);
    let ticket = desk
        .book
        .enter(&connection, Direction::Out, &stop, now)?;
    ticket.leads(Outside::Through(port))?;
    let socket = knock(&meeting_place(cube)).map_err(|_| {
        let text = format!("{cube} is not running");
        Failure::new(ErrorCode::Unavailable, text)
    })?;
    let first = if *proxy_protocol {
        let what = "visitor";
        let here = visitor.local_addr().or_fail(ErrorCode::Unavailable, what)?;
        let there = visitor.peer_addr().or_fail(ErrorCode::Unavailable, what)?;
        introduce(there, here)
    } else {
        Vec::new()
    };
    let (channel, _) = greeting::call(socket, &desk.key, &rights, &connection, &stop, now)?;
    let text = format!("port {port} -> {cube}:{at}, visitor {from}");
    desk.note(format!("opened   {text}"));
    let (amount, result) = carry_after(&first, visitor, channel, &stop);
    drop(ticket);
    desk.note_end(&text, amount, result);
    Ok(())
}
