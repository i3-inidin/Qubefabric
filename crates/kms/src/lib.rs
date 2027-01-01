//! Protects the keys of volumes with a key management service (KMS) that runs on
//! another computer.
//!
//! A volume key only lies on the disk of the server in wrapped form. Opening it
//! takes the KMS, and the KMS decides whether it still serves this server. A
//! stolen server is locked out there.
//!
//! The server always makes the connection, the KMS never does. Every provider
//! offers the same two things, see [`Work`]. There is one adapter for each:
//! `OpenBao`, AWS KMS, Azure Key Vault, Google Cloud KMS and `OVHcloud` KMS.
//!
//! **Limit:** the certificates of both sides do not withstand quantum computers. No KMS
//! offers that today. The exchange of keys does with `OpenBao`. With the providers on
//! the internet it does if they know the method.

mod aws;
mod azure;
mod bao;
mod config;
mod credential;
mod google;
mod ovh;
mod service;
mod web;

pub use config::{Kms, Provider};
pub use credential::Credential;
pub use service::{Question, Wrapped, answer, check, open, wrap};

/// What a KMS does for a server that has proven itself.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Work {
    /// Wraps a key.
    #[serde(rename_all = "camelCase")]
    Wrap {
        /// The key.
        #[serde(with = "qf_crypto::bytes")]
        key: Vec<u8>,
        /// What it is for. The same text is needed to open it.
        purpose: String,
    },
    /// Opens a wrapped key.
    #[serde(rename_all = "camelCase")]
    Open {
        /// As returned when it was wrapped.
        wrapped: String,
        /// What it is for.
        purpose: String,
    },
}
