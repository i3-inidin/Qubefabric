//! The signed confirmation that nothing was taken back.

use qf_crypto::{PublicKey, Purpose, SigningKey, digest, join};
use qf_service::{boot, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::state::State;

/// How long a confirmation is good for, in seconds.
const LIFETIME: u64 = 5 * 60;

/// The local authority confirms with its signature which state is in force:
/// which server, which epoch and revision, and the checksum of everything in it.
///
/// Its time counts from the start of the server, so changing the clock neither
/// extends nor renews it.
///
/// **Limit:** it brings its key along. The signature shows that nothing in it was
/// changed, not who made it. On a single server the origin is certain because it
/// comes through a socket that only root can create. Before it leaves the server
/// (area 2), its receiver must know the key beforehand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Standing {
    /// Name of the server, see [`State::host`].
    pub host: String,
    /// See [`State::epoch`].
    pub epoch: u64,
    /// See [`State::revision`].
    pub revision: u64,
    /// Checksum of the complete state.
    pub state: String,
    /// The start of the server in which this was confirmed.
    pub boot: String,
    /// Valid from this second after the start of the server.
    pub from: u64,
    /// No longer valid from this second on.
    pub until: u64,
    /// Public key of the local authority, as PEM.
    pub key: String,
    signature: Vec<u8>,
}

impl Standing {
    pub(crate) fn sign(state: &State, key: &SigningKey) -> Result<Self, Failure> {
        if state.epoch == 0 {
            let text = "nobody administers this server yet, see: qf-setup";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let what = "cannot confirm the state";
        let data = serde_json::to_vec(state).or_fail(ErrorCode::Invalid, what)?;
        let public = String::from_utf8(key.public()?.to_pem()?);
        let from = uptime()?;
        let mut standing = Self {
            host: state.host.clone(),
            epoch: state.epoch,
            revision: state.revision,
            state: digest(&data).to_string(),
            boot: boot()?,
            from,
            until: from + LIFETIME,
            key: public.or_fail(ErrorCode::Invalid, what)?,
            signature: Vec::new(),
        };
        standing.signature = key.sign(Purpose::Standing, &standing.bytes())?;
        Ok(standing)
    }

    fn bytes(&self) -> Vec<u8> {
        join(&[
            self.host.as_bytes(),
            &self.epoch.to_be_bytes(),
            &self.revision.to_be_bytes(),
            self.state.as_bytes(),
            self.boot.as_bytes(),
            &self.from.to_be_bytes(),
            &self.until.to_be_bytes(),
            self.key.as_bytes(),
        ])
    }

    /// Checks the signature, the start of the server and the time.
    ///
    /// # Errors
    ///
    /// `Denied` if it was changed, `Stale` if it is no longer valid.
    pub fn check(&self) -> Result<(), Failure> {
        let key = PublicKey::from_pem(self.key.as_bytes())?;
        if !key.verify(Purpose::Standing, &self.bytes(), &self.signature) {
            let text = "the confirmation of the state was changed";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        if self.boot != boot()? || !(self.from..self.until).contains(&uptime()?) {
            let text = "the confirmation of the state is no longer valid";
            return Err(Failure::new(ErrorCode::Stale, text));
        }
        Ok(())
    }
}
