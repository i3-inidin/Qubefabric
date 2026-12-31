//! Passkeys: a proof by a device, unlocked with a finger, a face or a PIN.
//!
//! The device signs a random number of the server together with the address of
//! the page. A copy of the page at another address gets nothing it could use.

use qf_crypto::{BrowserKey, Purpose, digest_bytes};
use qf_protocol::{Assertion, ORIGIN, Registration, open_origin};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

/// The name to which passkeys for [`ORIGIN`] are bound.
const HOME: &str = "localhost";
/// Flags of the device: somebody was there, and it recognized them.
const PRESENT: u8 = 1;
const RECOGNIZED: u8 = 1 << 2;
/// The passkey can be copied to further devices of its owner.
const SYNCED: u8 = 1 << 3;
/// Where the flags are, and how long the answer of a device is at least.
const FLAGS: usize = 32;
const SHORTEST: usize = 37;

/// A passkey of an account. It contains no secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Passkey {
    /// Chosen by the person, for example the name of the device.
    pub name: String,
    /// Chosen by the device.
    #[serde(with = "qf_crypto::bytes")]
    pub id: Vec<u8>,
    #[serde(with = "qf_crypto::bytes")]
    key: Vec<u8>,
    /// Whether an account elsewhere keeps copies of it.
    pub synced: bool,
    /// The name of the page for which it was created. It is worthless elsewhere.
    #[serde(default = "home", skip_serializing_if = "is_home")]
    place: String,
}

fn home() -> String {
    HOME.to_owned()
}

fn is_home(place: &str) -> bool {
    place == HOME
}

/// What a browser says about a proof.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
    #[serde(default)]
    cross_origin: bool,
}

impl Passkey {
    /// Accepts a new passkey that was created for exactly this content, on the server
    /// itself or at the address it has on the internet.
    ///
    /// # Errors
    ///
    /// `Denied` if it was created for something else.
    pub fn register(
        name: &str,
        made: &Registration,
        content: &[u8],
        address: Option<&str>,
    ) -> Result<Self, Failure> {
        let challenge = Purpose::Enrollment.challenge(content);
        let test = |place: &str| {
            let (client, device) = (&made.client_data, &made.authenticator_data);
            check("webauthn.create", client, device, &challenge, place)
        };
        let (place, flags) = match (test(HOME), address) {
            (Err(_), Some(address)) => (address, test(address)?),
            (flags, _) => (HOME, flags?),
        };
        BrowserKey::from_der(&made.key)?;
        if made.id.is_empty() || made.id.len() > 1023 {
            return Err(refused());
        }
        Ok(Self {
            name: name.to_owned(),
            id: made.id.clone(),
            key: made.key.clone(),
            synced: flags & SYNCED != 0,
            place: place.to_owned(),
        })
    }

    /// Whether it still works if this is the address of the web interface.
    #[must_use]
    pub fn fits(&self, address: Option<&str>) -> bool {
        is_home(&self.place) || address == Some(&*self.place)
    }

    /// Checks a proof for exactly this content.
    #[must_use]
    pub fn verify(&self, purpose: Purpose, content: &[u8], proof: &Assertion) -> bool {
        let (client, device) = (&proof.client_data, &proof.authenticator_data);
        let challenge = purpose.challenge(content);
        let checked = check("webauthn.get", client, device, &challenge, &self.place);
        if self.id != proof.id || checked.is_err() {
            return false;
        }
        let signed = [&device[..], &digest_bytes(client)].concat();
        BrowserKey::from_der(&self.key).is_ok_and(|key| key.verify(&signed, &proof.signature))
    }
}

/// Checks everything except for the signature and returns the flags.
fn check(
    kind: &str,
    client: &[u8],
    device: &[u8],
    challenge: &[u8],
    place: &str,
) -> Result<u8, Failure> {
    let said: ClientData = serde_json::from_slice(client).or_fail(ErrorCode::Denied, "passkey")?;
    let origin = match place {
        HOME => ORIGIN.to_owned(),
        name => open_origin(name),
    };
    let fits = said.kind == kind
        && said.challenge == qf_crypto::bytes::web_text(challenge)
        && said.origin == origin
        && !said.cross_origin;
    if !fits || device.len() < SHORTEST || device[..FLAGS] != digest_bytes(place.as_bytes()) {
        return Err(refused());
    }
    let flags = device[FLAGS];
    if flags & (PRESENT | RECOGNIZED) == PRESENT | RECOGNIZED {
        return Ok(flags);
    }
    let text = "the device must ask for a finger, a face or a PIN";
    Err(Failure::new(ErrorCode::Denied, text))
}

fn refused() -> Failure {
    Failure::new(ErrorCode::Denied, "the passkey was not accepted")
}
