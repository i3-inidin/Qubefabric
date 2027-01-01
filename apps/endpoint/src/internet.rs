//! The way to the internet. It leads through the gateway, which decides where a
//! Cube may go.

use std::net::{SocketAddr, TcpStream};

use qf_capability::Connection;
use qf_desk::Desk;
use qf_flow::{Talk, carry, carry_talk};
use qf_flow::gate::{Outcome, Wish, wish};
use qf_types::{ErrorCode, Failure};

use crate::outgoing::{Reached, reach, rights};

/// Whether this Cube may go there at all.
pub fn is_open(desk: &Desk) -> bool {
    rights(desk).is_ok_and(|rights| rights.goes_out())
}

/// Takes the data of the program to an address on the internet.
pub fn open(desk: &Desk, app: TcpStream, to: SocketAddr) {
    match send(desk, &Wish::Connect(to)) {
        Ok((reached, Outcome::Open(place))) => {
            let text = format!("the internet, {place}");
            desk.note(format!("opened   a connection to {text}"));
            let (amount, result) = carry(app, reached.channel, &reached.stop);
            drop(reached.ticket);
            desk.note_end(&format!("a connection to {text}"), amount, result);
        }
        Ok(_) => desk.refused(format!("failed   a connection to {to}: {}", unclear())),
        Err(failure) => {
            let text = if is_open(desk) {
                failure.to_string()
            } else {
                "this Cube may not reach the internet".to_owned()
            };
            desk.refused(format!("refused  a connection to {to}: {text}"));
        }
    }
}

/// Takes a conversation in single parcels to an address on the internet.
pub fn speak(desk: &Desk, talk: Talk) {
    let to = talk.to;
    match send(desk, &Wish::Speak(to)) {
        Ok((reached, Outcome::Open(place))) => {
            let text = format!("a conversation with the internet, {place} (UDP)");
            desk.note(format!("opened   {text}"));
            let (amount, result) = carry_talk(&talk, reached.channel, &reached.stop);
            drop(reached.ticket);
            desk.note_end(&text, amount, result);
        }
        Ok(_) => desk.refused(format!("failed   parcels to {to}: {}", unclear())),
        Err(failure) => {
            desk.refused(format!("refused  parcels to {to} (UDP): {failure}"));
            talk.rest();
        }
    }
}

/// Lets the gateway answer a question for a name.
pub fn ask(desk: &Desk, question: Vec<u8>) -> Result<Vec<u8>, Failure> {
    match send(desk, &Wish::Ask(question))? {
        (_, Outcome::Answer(answer)) => Ok(answer),
        _ => Err(unclear()),
    }
}

fn send(desk: &Desk, what: &Wish) -> Result<(Reached, Outcome), Failure> {
    let from = rights(desk)?.service().clone();
    let udp = matches!(what, Wish::Speak(_));
    let mut reached = reach(desk, &Connection::outward(from, udp))?;
    let (channel, outcome) = wish(reached.channel, &reached.stop, what)?;
    reached.channel = channel;
    Ok((reached, outcome))
}

fn unclear() -> Failure {
    let text = "the gateway does not answer as expected";
    Failure::new(ErrorCode::UnknownOutcome, text)
}
