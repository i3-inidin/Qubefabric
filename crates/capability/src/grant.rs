//! The proof that a rule is in force.

use qf_crypto::{PublicKey, Purpose, SigningKey, bytes, join};
use qf_identity::Identity;
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use crate::{Connection, Entry, Exit, LIFETIME};

/// The local authority confirms that one run may open one kind of connection.
///
/// All times are seconds since the server started, see `qf_service::uptime`.
/// The identity it belongs to names the server start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grant {
    /// The rule.
    pub connection: Connection,
    /// Checksum of the identity of the one run that may use it.
    identity: String,
    /// The confirmed state in which the rule was found.
    revision: u64,
    since: u64,
    until: u64,
    #[serde(with = "bytes")]
    signature: Vec<u8>,
}

impl Grant {
    /// Confirms a rule for one run, given by the checksum of its identity.
    ///
    /// # Errors
    ///
    /// Fails if signing is not possible.
    pub fn sign(
        connection: &Connection,
        identity: &str,
        revision: u64,
        now: u64,
        authority: &SigningKey,
    ) -> Result<Self, Failure> {
        let mut grant = Self {
            connection: connection.clone(),
            identity: identity.to_owned(),
            revision,
            since: now,
            until: now + LIFETIME,
            signature: Vec::new(),
        };
        grant.signature = authority.sign(Purpose::Grant, &grant.bytes())?;
        Ok(grant)
    }

    fn bytes(&self) -> Vec<u8> {
        let port = self.connection.port;
        join(&[
            self.connection.from.as_str().as_bytes(),
            self.connection.to.as_str().as_bytes(),
            if port.is_udp() { b"udp" } else { b"tcp" },
            &port.number().get().to_be_bytes(),
            self.identity.as_bytes(),
            &self.revision.to_be_bytes(),
            &self.since.to_be_bytes(),
            &self.until.to_be_bytes(),
        ])
    }

    /// Checks that this run may open this connection now.
    ///
    /// # Errors
    ///
    /// `Denied` if it belongs to something else or was changed, `Stale` if its
    /// time is over.
    pub fn check(
        &self,
        connection: &Connection,
        identity: &Identity,
        authority: &PublicKey,
        now: u64,
    ) -> Result<(), Failure> {
        let fits = self.connection == *connection
            && connection.from == identity.binding().service
            && self.identity == identity.digest().to_string()
            && authority.verify(Purpose::Grant, &self.bytes(), &self.signature);
        if !fits {
            let text = "the permission does not belong to this connection";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        if !(self.since..self.until).contains(&now) {
            let text = "the permission is no longer valid";
            return Err(Failure::new(ErrorCode::Stale, text));
        }
        Ok(())
    }
}

/// Everything the local authority says about the connections of one run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sheet {
    /// Name of the server.
    pub host: String,
    /// Epoch of the local authority. A run from an earlier one has no rights.
    pub epoch: u64,
    /// Public key of the local authority, as PEM. Grants of others are checked
    /// with it. It comes through a socket that only root can create, never from
    /// the one who wants to connect.
    pub authority: String,
    /// The confirmed state this is based on.
    pub revision: u64,
    /// Nothing in here counts from this second on.
    pub until: u64,
    /// What the run may open, with the proof for the other side.
    pub outgoing: Vec<Grant>,
    /// What the run has to accept.
    pub incoming: Vec<Connection>,
    /// Where Cubes may go on the internet. Only the gateway gets to know that.
    pub exits: Vec<Exit>,
    /// Which ports of the server are open to the internet. The same.
    pub entries: Vec<Entry>,
}
