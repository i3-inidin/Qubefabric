//! Signatures that also withstand quantum computers.
//!
//! The method is ML-DSA-65. The implementation comes from the OpenSSL library
//! of the operating system (3.5 or newer), so security updates of Debian apply
//! without rebuilding Qubefabric.
//!
//! Every signature is bound to a [`Purpose`]. A signature made for one purpose
//! is worthless for any other, even with the same key.
//!
//! A [`Channel`] is an encrypted connection between two endpoints that both prove
//! their key. A [`PageKey`] receives browsers, which prove nothing by themselves.

mod browser;
pub mod bytes;
mod certificate;
mod channel;
mod key;
mod locked;
mod page;
pub mod secret;
mod web_key;

use openssl::rand::rand_bytes;
use openssl::sha::sha256;
use qf_types::{Digest, ErrorCode, Failure, OrFail};

pub use browser::BrowserKey;
pub use certificate::Certificate;
pub use channel::{Channel, ChannelKey, Step};
pub use key::{Fingerprint, PublicKey, SigningKey};
pub use page::{PageKey, PageLine};
pub use web_key::{WebKey, request};

/// Joins fields into one text to be signed or hashed. Every field is preceded
/// by its length, so different fields can never lead to the same bytes.
#[must_use]
pub fn join(fields: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for field in fields {
        bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
        bytes.extend_from_slice(field);
    }
    bytes
}

/// The SHA-256 checksum.
#[must_use]
pub fn digest(data: &[u8]) -> Digest {
    Digest::from_sha256(sha256(data))
}

/// The same as plain bytes.
#[must_use]
pub fn digest_bytes(data: &[u8]) -> [u8; 32] {
    sha256(data)
}

/// A random name nobody can guess, as 64 hex digits.
///
/// # Errors
///
/// Fails if the system has no random numbers.
pub fn random_name() -> Result<String, Failure> {
    let mut bytes = [0; 32];
    rand_bytes(&mut bytes).or_fail(ErrorCode::Unavailable, "no random numbers")?;
    Ok(hex(&bytes))
}

/// A random key.
///
/// # Errors
///
/// Fails if the system has no random numbers.
pub fn random_key() -> Result<[u8; 32], Failure> {
    let mut key = [0; 32];
    rand_bytes(&mut key).or_fail(ErrorCode::Unavailable, "no random numbers")?;
    Ok(key)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a signature is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The operator accepts an image for use.
    ImageApproval,
    /// A run asks for its identity and proves that it owns its key.
    IdentityRequest,
    /// The issuer confirms the identity of a run.
    Identity,
    /// A run vouches for the key of its endpoint.
    Endpoint,
    /// The local authority permits one connection.
    Grant,
    /// The local authority confirms which state is in force.
    Standing,
    /// A person proves who they are and vouches for the key of a session.
    SignIn,
    /// A session asks the server for something.
    Request,
    /// A person confirms exactly one critical order.
    Confirmation,
    /// A device creates a passkey for an account.
    Enrollment,
}

impl Purpose {
    const fn name(self) -> &'static str {
        match self {
            Self::ImageApproval => "image-approval",
            Self::IdentityRequest => "identity-request",
            Self::Identity => "identity",
            Self::Endpoint => "endpoint",
            Self::Grant => "grant",
            Self::Standing => "standing",
            Self::SignIn => "sign-in",
            Self::Request => "request",
            Self::Confirmation => "confirmation",
            Self::Enrollment => "enrollment",
        }
    }

    /// A passkey signs this checksum instead of the content.
    #[must_use]
    pub fn challenge(self, content: &[u8]) -> [u8; 32] {
        sha256(&self.message(content))
    }

    /// The bytes that are really signed: format, purpose and content.
    #[must_use]
    pub fn message(self, content: &[u8]) -> Vec<u8> {
        let mut message = b"qubefabric-prototype-1\0".to_vec();
        message.extend_from_slice(self.name().as_bytes());
        message.push(0);
        message.extend_from_slice(content);
        message
    }
}
