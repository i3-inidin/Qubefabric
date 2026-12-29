//! Answers the program's questions for names.

use std::collections::HashSet;
use std::net::UdpSocket;
use std::time::Duration;

use qf_flow::dns;
use qf_types::quoted;

use crate::desk::Desk;

/// So many different unknown names are noted. Some programs ask for many.
const NOTED: usize = 64;

/// Answers one question after the other, forever.
pub fn answer(desk: &Desk, socket: &UdpSocket) {
    let mut question = [0; dns::LIMIT];
    let mut noted = HashSet::new();
    loop {
        let Ok((length, from)) = socket.recv_from(&mut question) else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let mut unknown = None;
        let reply = dns::answer(&question[..length], |name| {
            let service = desk.book.reachable(name);
            if service.is_none() {
                unknown = Some(quoted(name));
            }
            desk.names().address(&service?)
        });
        if let Some(reply) = reply {
            let _ = socket.send_to(&reply, from);
        }
        // Tells an administrator why a program does not find something.
        if let Some(name) = unknown
            && noted.len() < NOTED
            && noted.insert(name.clone())
        {
            desk.note(format!(
                "unknown  the program asked for \"{name}\", which it may not reach"
            ));
        }
    }
}
