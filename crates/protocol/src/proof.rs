//! How a person proves that it is them.

use serde::{Deserialize, Serialize};

/// The address of the web interface. Passkeys are bound to it. Only programs on
/// the server itself reach it, so others come through a tunnel of their own.
pub const ORIGIN: &str = "http://localhost:7480";
/// Its port.
pub const WEB_PORT: u16 = 7480;

/// A proof for one content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Proof {
    /// A signature with the personal key. It withstands quantum computers.
    Key(Vec<u8>),
    /// The answer of a passkey. It does not yet.
    Passkey(Assertion),
}

/// What a passkey answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Assertion {
    /// Which passkey it is.
    pub id: Vec<u8>,
    /// What the device says about itself.
    pub authenticator_data: Vec<u8>,
    /// What the browser says about the page.
    pub client_data: Vec<u8>,
    /// Over both of them.
    pub signature: Vec<u8>,
}

/// What a device returns when it creates a passkey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Registration {
    /// Name chosen by the device.
    pub id: Vec<u8>,
    /// The public key, as browsers export it.
    pub key: Vec<u8>,
    /// What the device says about itself.
    pub authenticator_data: Vec<u8>,
    /// What the browser says about the page.
    pub client_data: Vec<u8>,
}
