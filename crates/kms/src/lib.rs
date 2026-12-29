//! Protects the keys of volumes with a key management service (KMS) that runs on
//! another computer.
//!
//! A volume key only lies on the disk of the server in wrapped form. Opening it
//! takes the KMS, and the KMS decides whether it still serves this server. A
//! stolen server is locked out there.
//!
//! The server always makes the connection, the KMS never does. Every provider
//! offers the same three things, see [`Work`]. So far there is one adapter, for
//! OpenBao and servers that speak the same language.
//!
//! **Limit:** the exchange of keys with the KMS withstands quantum computers, the
//! certificates of both sides do not. No KMS offers that today.
//!
//! **Not covered yet:** other providers.

mod bao;
mod config;
mod credential;
mod service;
mod web;

pub use config::Kms;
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
