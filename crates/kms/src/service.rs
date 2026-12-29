//! Talks to the KMS from a service that has no rights on this server.
//!
//! What comes back over the network is read there, not by the helper with root
//! rights. The service stores nothing and forgets everything after each answer.

use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::config::Kms;
use crate::credential::Credential;
use crate::{Work, bao};

/// One piece of work, with everything needed for it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    kms: Kms,
    #[serde(with = "qf_crypto::bytes")]
    credential: Vec<u8>,
    work: Work,
}

/// The answer.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Answer(#[serde(with = "qf_crypto::bytes")] Vec<u8>);

/// A key that only the KMS can open, and which KMS that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Wrapped {
    /// The KMS.
    pub kms: Kms,
    /// As returned by it.
    pub text: String,
}

/// Does the work, inside the service.
///
/// # Errors
///
/// `Unavailable` if the KMS cannot be asked, `Denied` if it refuses.
pub fn answer(question: &Question) -> Result<Answer, Failure> {
    let Question {
        kms,
        credential,
        work,
    } = question;
    kms.check()?;
    bao::run(kms, &Credential::from_pem(credential)?, work).map(Answer)
}

fn ask(kms: &Kms, credential: &Credential, work: Work) -> Result<Vec<u8>, Failure> {
    let question = Question {
        kms: kms.clone(),
        credential: credential.to_pem()?,
        work,
    };
    call(Service::Keys, &question).map(|Answer(data)| data)
}

/// Lets the KMS wrap a key.
///
/// # Errors
///
/// Fails if it cannot be reached or refuses.
pub fn wrap(kms: &Kms, by: &Credential, key: &[u8], purpose: &str) -> Result<Wrapped, Failure> {
    let work = Work::Wrap {
        key: key.to_vec(),
        purpose: purpose.to_owned(),
    };
    let text = ask(kms, by, work)?;
    let text = String::from_utf8(text).or_fail(ErrorCode::Unavailable, "answer of the KMS")?;
    Ok(Wrapped {
        kms: kms.clone(),
        text,
    })
}

/// Lets the KMS open a key.
///
/// # Errors
///
/// Fails if it cannot be reached or refuses, or if the key was wrapped for
/// something else.
pub fn open(wrapped: &Wrapped, by: &Credential, purpose: &str) -> Result<Vec<u8>, Failure> {
    let work = Work::Open {
        wrapped: wrapped.text.clone(),
        purpose: purpose.to_owned(),
    };
    ask(&wrapped.kms, by, work)
}

/// Makes sure that the KMS wraps and opens keys for this server.
///
/// # Errors
///
/// Says what is missing.
pub fn check(kms: &Kms, by: &Credential) -> Result<(), Failure> {
    kms.check()?;
    let (key, purpose) = (qf_crypto::random_name()?, "qubefabric check");
    let wrapped = wrap(kms, by, key.as_bytes(), purpose)?;
    if open(&wrapped, by, purpose)? == key.as_bytes() {
        return Ok(());
    }
    let text = "the KMS did not return the key it was given";
    Err(Failure::new(ErrorCode::Denied, text))
}
