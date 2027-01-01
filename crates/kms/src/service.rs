//! Talks to the KMS from a service that has no rights on this server.
//!
//! What comes back over the network is read there, not by the helper with root
//! rights. The service stores nothing and forgets everything after each answer.

use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::config::{Kms, Provider};
use crate::credential::Credential;
use crate::{Work, aws, azure, bao, google, ovh};

/// One piece of work, with everything needed for it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    kms: Kms,
    /// A [`Credential`] or a secret, depending on the provider.
    #[serde(with = "qf_crypto::bytes")]
    proof: Vec<u8>,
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
    let Question { kms, proof, work } = question;
    kms.check()?;
    let secret = || {
        let text = std::str::from_utf8(proof).or_fail(ErrorCode::Invalid, "access to the KMS")?;
        Ok::<_, Failure>(text.trim())
    };
    let done = match kms.provider {
        Provider::OpenBao => bao::run(kms, &Credential::from_pem(proof)?, work),
        Provider::Aws => aws::run(kms, secret()?, work),
        Provider::Azure => azure::run(kms, secret()?, work),
        Provider::Google => google::run(kms, secret()?, work),
        Provider::Ovh => ovh::run(kms, secret()?, work),
    };
    done.map(Answer)
}

fn ask(kms: &Kms, proof: &[u8], work: Work) -> Result<Vec<u8>, Failure> {
    let question = Question {
        kms: kms.clone(),
        proof: proof.to_vec(),
        work,
    };
    call(Service::Keys, &question).map(|Answer(data)| data)
}

/// Lets the KMS wrap a key. `by` is the access of this server: the stored form of its
/// [`Credential`], or the secret that it got from the provider.
///
/// # Errors
///
/// Fails if it cannot be reached or refuses.
pub fn wrap(kms: &Kms, by: &[u8], key: &[u8], purpose: &str) -> Result<Wrapped, Failure> {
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
pub fn open(wrapped: &Wrapped, by: &[u8], purpose: &str) -> Result<Vec<u8>, Failure> {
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
pub fn check(kms: &Kms, by: &[u8]) -> Result<(), Failure> {
    kms.check()?;
    let (key, purpose) = (qf_crypto::random_name()?, "qubefabric check");
    let wrapped = wrap(kms, by, key.as_bytes(), purpose)?;
    if open(&wrapped, by, purpose)? == key.as_bytes() {
        return Ok(());
    }
    let text = "the KMS did not return the key it was given";
    Err(Failure::new(ErrorCode::Denied, text))
}
