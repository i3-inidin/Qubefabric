//! How two endpoints convince each other before any data flows.

use std::os::unix::net::UnixStream;
use std::sync::Arc;

use qf_capability::{Connection, Grant, Pass};
use qf_crypto::{Channel, ChannelKey};
use qf_identity::Identity;
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use crate::line::Line;
use crate::{Book, Direction, Rights, Stop, Ticket};

/// First words of the caller, inside of the encrypted channel.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Hello {
    pass: Pass,
    grant: Grant,
}

/// The answer.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Reply {
    Welcome(Box<Pass>),
    Refused(String),
}

/// Opens a connection to another endpoint. On return both sides have agreed.
///
/// # Errors
///
/// `Denied` if the other side is not the wanted service or refuses.
pub fn call(
    socket: UnixStream,
    key: &ChannelKey,
    rights: &Rights,
    connection: &Connection,
    stop: &Stop,
    now: u64,
) -> Result<(Channel, Identity), Failure> {
    let grant = rights.grant(&connection.to, connection.port);
    let grant = grant.ok_or_else(|| Failure::new(ErrorCode::Denied, "not allowed"))?;
    let mut line = Line::greet(key.call(socket)?, stop)?;
    line.send(&Hello {
        pass: rights.pass.clone(),
        grant: grant.clone(),
    })?;
    match line.receive()? {
        Reply::Refused(reason) => {
            let reason = qf_types::quoted(&reason);
            let text = format!("{} refused: {reason}", connection.to);
            Err(Failure::new(ErrorCode::Denied, text))
        }
        Reply::Welcome(pass) => {
            let proven = line.channel.peer()?;
            let peer = pass.check(&proven, &rights.issuer, rights.domain(), now)?;
            if peer.binding().service != connection.to {
                let text = format!(
                    "{} answered instead of {}",
                    peer.binding().service,
                    connection.to
                );
                return Err(Failure::new(ErrorCode::Denied, text));
            }
            Ok((line.channel, peer))
        }
    }
}

/// Another endpoint with a proven identity and permission, waiting for the
/// answer.
pub struct Guest {
    channel: Channel,
    ticket: Ticket,
    stop: Arc<Stop>,
    pass: Pass,
    /// Who is calling.
    pub identity: Identity,
    /// What they want.
    pub connection: Connection,
}

/// Why a guest was turned away.
#[derive(Debug)]
pub struct Refusal {
    /// What was wanted. Unknown if the other side proved nothing.
    pub connection: Option<Connection>,
    /// Why not.
    pub reason: Failure,
}

/// Receives another endpoint and checks who it is and what it may do. The caller
/// gets to hear about a refusal, but not more than that.
///
/// # Errors
///
/// Fails if anything is wrong with its proofs or if the own book does not permit
/// the connection.
pub fn receive(
    socket: UnixStream,
    key: &ChannelKey,
    book: &Arc<Book>,
    now: u64,
) -> Result<Guest, Refusal> {
    let unknown = |reason| Refusal {
        connection: None,
        reason,
    };
    let stop = Arc::new(Stop::new().map_err(unknown)?);
    let rights = book.rights(now).map_err(unknown)?;
    let channel = key.answer(socket).map_err(unknown)?;
    let mut line = Line::greet(channel, &stop).map_err(unknown)?;
    let hello: Hello = line.receive().map_err(unknown)?;
    let connection = hello.grant.connection.clone();
    let checked = line.channel.peer().and_then(|proven| {
        let peer = hello
            .pass
            .check(&proven, &rights.issuer, rights.domain(), now)?;
        // The proof of the caller and the own book are independent of each other.
        hello
            .grant
            .check(&connection, &peer, &rights.authority, now)?;
        let ticket = book.enter(&connection, Direction::In, &stop, now)?;
        Ok((peer, ticket))
    });
    match checked {
        Ok((identity, ticket)) => Ok(Guest {
            channel: line.channel,
            ticket,
            stop,
            pass: rights.pass.clone(),
            identity,
            connection,
        }),
        Err(reason) => {
            let _ = line.send(&Reply::Refused("not allowed".to_owned()));
            Err(Refusal {
                connection: Some(connection),
                reason,
            })
        }
    }
}

impl Guest {
    /// The signal that ends this connection.
    #[must_use]
    pub fn stop(&self) -> &Stop {
        &self.stop
    }

    /// Lets the guest in. From here on data may flow.
    ///
    /// # Errors
    ///
    /// Fails if the guest has gone in the meantime.
    pub fn welcome(self) -> Result<(Channel, Ticket, Arc<Stop>), Failure> {
        let mut line = Line::new(self.channel, &self.stop);
        line.send(&Reply::Welcome(Box::new(self.pass)))?;
        Ok((line.channel, self.ticket, self.stop))
    }

    /// Turns the guest away for a reason that has nothing to do with rights.
    pub fn refuse(self, reason: &str) {
        let mut line = Line::new(self.channel, &self.stop);
        let _ = line.send(&Reply::Refused(reason.to_owned()));
    }
}
