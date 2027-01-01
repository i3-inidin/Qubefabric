//! How a person proves that it is them.

use serde::{Deserialize, Serialize};

/// The address of the web interface on the server itself. Passkeys are bound to it.
/// From another computer it is only reached through a tunnel.
pub const ORIGIN: &str = "http://localhost:7480";
/// Its port.
pub const WEB_PORT: u16 = 7480;
/// The port at which it is reached from the internet, if the server has a name there.
pub const OPEN_PORT: u16 = 7443;

/// The address of the web interface under this name. Always encrypted.
#[must_use]
pub fn open_origin(name: &str) -> String {
    format!("https://{name}:{OPEN_PORT}")
}

/// A proof for one content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Proof {
    /// A signature with the personal key. It withstands quantum computers.
    Key(Vec<u8>),
    /// The answer of a passkey. It does not yet.
    Passkey(Assertion),
    /// The answer of an identity service.
    External(Voucher),
}

/// What an identity service gives the browser. Only this server can exchange it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Voucher {
    /// Valid once.
    pub code: String,
    /// Proves that it belongs to the browser that has asked.
    pub verifier: String,
    /// Address of the page that has asked.
    pub origin: String,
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
