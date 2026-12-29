//! The proof of who somebody is.

use qf_crypto::{PublicKey, Purpose, SigningKey, bytes, join};
use qf_identity::{Document, Domain, Identity};
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use crate::{LIFETIME, Sheet};

/// The identity of a run together with the key of its endpoint.
///
/// The key of the run itself never reaches the endpoint. The run only vouches
/// for the endpoint's own key, for a few minutes at a time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pass {
    identity: Document,
    #[serde(with = "bytes")]
    key: Vec<u8>,
    until: u64,
    #[serde(with = "bytes")]
    signature: Vec<u8>,
}

impl Pass {
    /// Vouches for the key of an endpoint with the key of its run.
    ///
    /// # Errors
    ///
    /// Fails if signing is not possible.
    pub fn new(
        identity: &Identity,
        run: &SigningKey,
        endpoint: &PublicKey,
        now: u64,
    ) -> Result<Self, Failure> {
        let until = now + LIFETIME;
        let content = content(identity, endpoint.as_raw(), until);
        Ok(Self {
            identity: identity.to_document(),
            key: endpoint.as_raw().to_vec(),
            until,
            signature: run.sign(Purpose::Endpoint, &content)?,
        })
    }

    /// Finds out who is on the other side of a channel. `proven` is the key that
    /// the channel has proven, `domain` the own server, epoch and server start.
    ///
    /// # Errors
    ///
    /// `Denied` if any part does not fit, `Stale` if its time is over.
    pub fn check(
        &self,
        proven: &PublicKey,
        issuer: &PublicKey,
        domain: &Domain,
        now: u64,
    ) -> Result<Identity, Failure> {
        let denied = |text: &str| Failure::new(ErrorCode::Denied, text);
        let identity = Identity::from_document(self.identity.clone())
            .filter(|identity| identity.is_from(issuer))
            .ok_or_else(|| denied("the identity was not issued here"))?;
        if identity.binding().domain != *domain {
            return Err(denied("the identity belongs to another server or epoch"));
        }
        let content = content(&identity, &self.key, self.until);
        let vouched = identity
            .key()
            .verify(Purpose::Endpoint, &content, &self.signature);
        if self.key != proven.as_raw() || !vouched {
            return Err(denied("the identity does not belong to this channel"));
        }
        if now >= self.until {
            let text = "the proof of identity is no longer valid";
            return Err(Failure::new(ErrorCode::Stale, text));
        }
        Ok(identity)
    }

    /// The identity, unchecked. For the endpoint it was made for.
    #[must_use]
    pub fn identity(&self) -> Option<Identity> {
        Identity::from_document(self.identity.clone())
    }

    /// Not valid any more from this second on.
    #[must_use]
    pub const fn until(&self) -> u64 {
        self.until
    }
}

fn content(identity: &Identity, key: &[u8], until: u64) -> Vec<u8> {
    let digest = identity.digest();
    join(&[digest.as_bytes(), key, &until.to_be_bytes()])
}

/// All an endpoint needs for a few minutes. Contains no secret.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Passport {
    /// Shown to others.
    pub pass: Pass,
    /// Public key of the issuer, as PEM. Identities of others are checked with it.
    pub issuer: String,
    /// The own permissions.
    pub sheet: Sheet,
}
