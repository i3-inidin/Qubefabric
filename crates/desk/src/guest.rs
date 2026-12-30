//! Receives other endpoints.

use std::os::unix::net::UnixStream;

use qf_flow::greeting::{self, Guest, Refusal};
use qf_service::{is_endpoint, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::sockopt::socket_peercred;

use crate::Desk;

/// Checks who is calling and what they may do. Whoever has to stay out is noted.
pub fn receive(desk: &Desk, socket: UnixStream) -> Option<Guest> {
    let known = socket_peercred(&socket)
        .or_fail(ErrorCode::Unavailable, "caller")
        .and_then(|peer| {
            if is_endpoint(peer.uid.as_raw()) {
                return uptime();
            }
            let text = "this is no endpoint of a Cube";
            Err(Failure::new(ErrorCode::Denied, text))
        });
    let guest = match known {
        Ok(now) => greeting::receive(socket, &desk.key, &desk.book, now),
        Err(reason) => Err(Refusal {
            connection: None,
            reason,
        }),
    };
    match guest {
        Ok(guest) => Some(guest),
        Err(Refusal { connection, reason }) => {
            let wanted = connection.map_or_else(
                || "a caller without proof".to_owned(),
                |connection| connection.to_string(),
            );
            desk.refused(format!("refused  {wanted}: {reason}"));
            None
        }
    }
}
