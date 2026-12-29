//! Asks the issuer, which runs as a service of its own.

use qf_crypto::PublicKey;
use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::binding::{Document, Identity, Request};

/// The answer of the service `qf-issuer`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Issued {
    identity: Document,
    /// Public key of the issuer, as PEM.
    issuer: String,
}

impl Issued {
    /// Combines an identity with the key it can be checked with.
    ///
    /// # Errors
    ///
    /// Fails if the key cannot be written down.
    pub fn new(identity: &Identity, issuer: &PublicKey) -> Result<Self, Failure> {
        let issuer = String::from_utf8(issuer.to_pem()?);
        Ok(Self {
            identity: identity.to_document(),
            issuer: issuer.or_fail(ErrorCode::Invalid, "issuer")?,
        })
    }
}

/// Obtains an identity and checks that it belongs to this very request. Also
/// returns the key of the issuer, with which others can be checked.
///
/// # Errors
///
/// Fails if the issuer refuses or its answer does not fit.
pub fn obtain(request: &Request) -> Result<(Identity, PublicKey), Failure> {
    let answer: Issued = call(Service::Issuer, &request.to_document())?;
    let issuer = PublicKey::from_pem(answer.issuer.as_bytes())?;
    Identity::from_document(answer.identity)
        .filter(|identity| identity.is_for(&request.binding, &issuer))
        .filter(|identity| identity.key().fingerprint() == request.key.fingerprint())
        .ok_or_else(|| {
            let text = "the issued identity does not belong to this run";
            Failure::new(ErrorCode::Denied, text)
        })
        .map(|identity| (identity, issuer))
}
