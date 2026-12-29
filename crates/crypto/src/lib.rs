//! Signatures that also withstand quantum computers.
//!
//! The method is ML-DSA-65. The implementation comes from the OpenSSL library
//! of the operating system (3.5 or newer), so security updates of Debian apply
//! without rebuilding Qubefabric.
//!
//! Every signature is bound to a [`Purpose`]. A signature made for one purpose
//! is worthless for any other, even with the same key.

mod key;

pub use key::{Fingerprint, PublicKey, SigningKey};

/// What a signature is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The operator accepts an image for use.
    ImageApproval,
    /// A run asks for its identity and proves that it owns its key.
    IdentityRequest,
    /// The issuer confirms the identity of a run.
    Identity,
}

impl Purpose {
    const fn name(self) -> &'static str {
        match self {
            Self::ImageApproval => "image-approval",
            Self::IdentityRequest => "identity-request",
            Self::Identity => "identity",
        }
    }

    /// The bytes that are really signed: format, purpose and content.
    fn message(self, content: &[u8]) -> Vec<u8> {
        let mut message = b"qubefabric-prototype-1\0".to_vec();
        message.extend_from_slice(self.name().as_bytes());
        message.push(0);
        message.extend_from_slice(content);
        message
    }
}
