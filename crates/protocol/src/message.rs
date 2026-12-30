//! What can be said.

use qf_crypto::{digest, join};
use qf_types::{Digest, Failure};
use serde::{Deserialize, Serialize};

use crate::proof::{Assertion, Proof, Registration};

/// Exit codes shared by all programs.
pub mod exit {
    /// The order failed or was refused.
    pub const FAILED: u8 = 1;
    /// The function does not exist yet.
    pub const NOT_AVAILABLE: u8 = 3;
    /// The order is still being carried out.
    pub const RUNNING: u8 = 5;
}

/// First words of the server.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Greeting {
    /// Random and only valid for this connection.
    pub nonce: String,
}

/// The one message of a client.
#[derive(Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Message {
    /// Asks for a random number for signing in with a passkey. Until the person
    /// has touched their device, a connection would long be closed.
    Begin,
    /// Opens a session with a passkey. It names its account itself.
    SignInWithPasskey {
        /// The random number.
        challenge: String,
        /// Public key of the new session, as browsers export it.
        session_key: Vec<u8>,
        /// Made over [`passkey_content`].
        proof: Assertion,
    },
    /// Asks what an invitation is for.
    Invitation {
        /// Its secret code.
        code: String,
    },
    /// Uses an invitation to add a passkey.
    Enroll {
        /// Its secret code.
        code: String,
        /// What the device has created for this code.
        made: Registration,
    },
    /// Opens a session.
    SignIn {
        /// Name of the account.
        account: String,
        /// Public key of the new session.
        session_key: Vec<u8>,
        /// Made with the personal key over [`sign_in_content`].
        signature: Vec<u8>,
    },
    /// Asks for something within a session.
    Request {
        /// Name of the session.
        session: String,
        /// A [`Command`] as JSON. The signature covers exactly these characters.
        body: String,
        /// Made with the key of the session over [`request_content`].
        signature: Vec<u8>,
    },
}

/// The content signed with the personal key when signing in.
#[must_use]
pub fn sign_in_content(nonce: &str, account: &str, session_key: &[u8]) -> Vec<u8> {
    join(&[nonce.as_bytes(), account.as_bytes(), session_key])
}

/// The content signed with a passkey when signing in.
#[must_use]
pub fn passkey_content(challenge: &str, session_key: &[u8]) -> Vec<u8> {
    join(&[challenge.as_bytes(), session_key])
}

/// The content signed with the key of the session.
#[must_use]
pub fn request_content(nonce: &str, session: &str, body: &str) -> Vec<u8> {
    join(&[nonce.as_bytes(), session.as_bytes(), body.as_bytes()])
}

/// What a signed-in person can ask for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "ask",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Command {
    /// Shows the own account and its roles.
    Account,
    /// Ends the session.
    SignOut,
    /// Activates a role for a limited time.
    Activate {
        /// Name of the role.
        role: String,
        /// Duration.
        minutes: u32,
    },
    /// Shows what a Cube is doing.
    Status {
        /// Name of the Cube.
        cube: String,
    },
    /// Shows what a Cube has written to its output.
    Output {
        /// Name of the Cube.
        cube: String,
        /// How many lines.
        last: u32,
    },
    /// Lists the keys whose images are accepted.
    TrustedKeys,
    /// Lists who may reach whom.
    Connections,
    /// Lists what is permitted between Cubes and the internet.
    Internet,
    /// Lists the websites.
    Sites,
    /// Shows which connections of a Cube were opened, ended and refused.
    ConnectionLog {
        /// Name of the Cube.
        cube: String,
    },
    /// Shows how the connection to the KMS is doing.
    Kms,
    /// Shows the certificate of this server for the KMS.
    KmsCertificate,
    /// Lists all volumes.
    Volumes,
    /// Lists updates that are not over, and the maintenance window.
    Updates,
    /// Shows how the server itself is doing.
    Server,
    /// Everything a user interface shows at a glance, as data.
    Overview,
    /// What an image folder contains, as data.
    Image {
        /// Absolute path on the server.
        folder: String,
    },
    /// The latest entries of the audit, as data.
    Entries {
        /// How many.
        last: u32,
    },
    /// Shows the latest entries of the audit.
    Audit {
        /// How many.
        last: u32,
    },
    /// Says what became of an order. Never carries it out.
    Order {
        /// Name of its preview.
        order: String,
    },
    /// Shows what an order would do. Changes nothing.
    Preview {
        /// The order.
        order: Order,
    },
    /// Carries out an order after its preview was confirmed.
    Execute {
        /// Name of the preview.
        preview: String,
        /// The same order again, in full.
        order: Order,
        /// What was shown, see [`Preview::digest`].
        digest: String,
        /// Made over the digest, if the order needs it.
        proof: Option<Proof>,
    },
}

/// Something that changes the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Order {
    /// Starts a Cube.
    StartCube {
        /// Name of the Cube.
        cube: String,
        /// Its manifest, as written.
        manifest: String,
        /// Absolute path of the image folder on the server.
        images: String,
    },
    /// Asks a Cube to stop.
    StopCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Ends a Cube at once. Unsaved work is lost.
    ForceEnd {
        /// Name of the Cube.
        cube: String,
    },
    /// Replaces a running Cube by a new version, once nobody is connected to it.
    UpdateCube {
        /// Name of the Cube.
        cube: String,
        /// Its new manifest, as written.
        manifest: String,
        /// Absolute path of the image folder on the server.
        images: String,
    },
    /// Replaces it by its former version in the same way.
    RevertCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Stops all Cubes in an orderly way and restarts the server.
    RestartServer,
    /// Does not wait any longer, but cuts off exactly what the preview named.
    ForceUpdate {
        /// Name of the Cube, or nothing for the restart of the server.
        cube: Option<String>,
    },
    /// Breaks an update off and lets everybody in again.
    CancelUpdate {
        /// The same.
        cube: Option<String>,
    },
    /// Lets an update continue after the end of the maintenance window.
    ContinueUpdate {
        /// The same.
        cube: Option<String>,
    },
    /// Updates only begin at this time of day.
    SetWindow {
        /// For example `22:00-04:00`, by the clock of the server.
        times: String,
        /// Whether a person decides at its end about updates that still wait.
        ask: bool,
    },
    /// Updates may begin at any time.
    ClearWindow,
    /// Accepts images signed with this key.
    TrustKey {
        /// The public key in PEM form.
        key: String,
    },
    /// No longer accepts images signed with this key.
    DistrustKey {
        /// Short name of the key.
        key: String,
    },
    /// Lets one Cube open connections to another one.
    Allow {
        /// The Cube that opens the connection.
        from: String,
        /// The Cube that is reached.
        to: String,
        /// The TCP port at which it listens.
        port: String,
    },
    /// No longer permits that and cuts off open connections.
    Withdraw {
        /// The Cube that opens the connection.
        from: String,
        /// The Cube that is reached.
        to: String,
        /// The TCP port at which it listens.
        port: String,
    },
    /// Lets a Cube open connections to a target on the internet.
    AllowInternet {
        /// The Cube.
        cube: String,
        /// The target: `*`, a name, a range of addresses, each with `:port`.
        to: String,
    },
    /// No longer permits that and cuts off open connections.
    WithdrawInternet {
        /// The Cube.
        cube: String,
        /// The target.
        to: String,
    },
    /// Leads everybody who connects to a port of the server to a Cube.
    OpenPort {
        /// The TCP port of the server.
        port: String,
        /// The Cube.
        cube: String,
        /// The TCP port at which it listens.
        at: String,
        /// Whether it learns the address of each visitor with the PROXY protocol.
        proxy_protocol: bool,
    },
    /// Closes a port and cuts off its visitors.
    ClosePort {
        /// The TCP port of the server.
        port: String,
    },
    /// Publishes a website.
    AddSite {
        /// Its full name.
        name: String,
        /// The Cube with the pages.
        cube: String,
        /// The TCP port at which it listens.
        port: String,
        /// Certificate for the name and those that vouch for it, in PEM form.
        certificate: String,
        /// Its private key in PEM form. **Secret.**
        key: String,
    },
    /// Replaces the certificate of a website.
    SetCertificate {
        /// Name of the website.
        name: String,
        /// The new certificate, in PEM form.
        certificate: String,
        /// Its private key in PEM form. **Secret.**
        key: String,
    },
    /// Ends a website.
    RemoveSite {
        /// Its name.
        name: String,
    },
    /// Connects the server to a key management service.
    SetKms {
        /// Its address.
        address: String,
        /// Certificates that vouch for it, in PEM form.
        authority: String,
        /// Name of the key there.
        key: String,
    },
    /// Deletes a volume with its data.
    DeleteVolume {
        /// The Cube it belongs to.
        cube: String,
        /// Its name.
        volume: String,
    },
    /// Moves the logs to another disk.
    MoveLogs {
        /// Full path of an existing folder there.
        to: String,
    },
    /// Lets the own account add a passkey in a browser.
    InvitePasskey {
        /// Name for it.
        name: String,
    },
    /// Removes a passkey from the own account.
    RemovePasskey {
        /// Its name.
        name: String,
    },
    /// Lets a further person sign in.
    AddAccount {
        /// Name of the account.
        account: String,
        /// Public part of their personal key, in PEM form.
        key: String,
        /// Names of the roles they may activate.
        roles: Vec<String>,
    },
    /// Removes an account. Its sessions end at once.
    RemoveAccount {
        /// Name of the account.
        account: String,
    },
}

/// What an order would do, in words for the person who decides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preview {
    /// Name of this preview. It can be used for one order only.
    pub name: String,
    /// The effects.
    pub text: String,
    /// The state of the server this is based on. It changes with everything the
    /// order depends on, even if the effects read the same afterwards.
    pub base: String,
    /// The role that is needed but not active.
    pub missing_role: Option<String>,
    /// Whether the person must confirm with their personal key.
    pub needs_proof: bool,
}

impl Preview {
    /// Checksum of what was shown together with the order it belongs to. Both
    /// sides calculate it, so a person confirms exactly what they have seen.
    #[must_use]
    pub fn digest(&self, order: &Order) -> Digest {
        let order = serde_json::to_vec(order).unwrap_or_default();
        let fields = [
            self.name.as_bytes(),
            &order,
            self.text.as_bytes(),
            self.base.as_bytes(),
        ];
        digest(&join(&fields))
    }
}

/// The last words of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Reply {
    /// The session is open.
    SignedIn {
        /// Its name.
        session: String,
        /// When it ends.
        minutes: u64,
    },
    /// The random number asked for.
    Challenge {
        /// Valid for one attempt within a few minutes.
        challenge: String,
    },
    /// What an invitation is for.
    Invited {
        /// Name of the account.
        account: String,
        /// Name for the passkey.
        name: String,
    },
    /// The effects of an order.
    Preview(Preview),
    /// Something for a user interface to arrange.
    Data {
        /// Its fields are described where it is made.
        data: serde_json::Value,
    },
    /// Anything else. The code is the exit code for the user, 0 means success.
    Result {
        /// Exit code.
        code: u8,
        /// What to tell the person.
        text: String,
    },
}

impl From<&Failure> for Reply {
    fn from(failure: &Failure) -> Self {
        let missing = failure.is_missing_function();
        Self::Result {
            code: if missing {
                exit::NOT_AVAILABLE
            } else {
                exit::FAILED
            },
            text: failure.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_survives_the_trip_and_unknown_fields_do_not() {
        let command = Command::Preview {
            order: Order::StopCube {
                cube: "web".to_owned(),
            },
        };
        let text = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), command);
        let extended = text.replace("\"web\"", "\"web\",\"force\":true");
        assert!(serde_json::from_str::<Command>(&extended).is_err());
    }

    #[test]
    fn the_digest_covers_name_order_and_text() {
        let order = |cube: &str| Order::StopCube {
            cube: cube.to_owned(),
        };
        let preview = Preview {
            name: "n".to_owned(),
            text: "t".to_owned(),
            base: "b".to_owned(),
            missing_role: None,
            needs_proof: false,
        };
        let mut other = preview.clone();
        other.text.push('!');
        assert_ne!(preview.digest(&order("a")), preview.digest(&order("b")));
        assert_ne!(preview.digest(&order("a")), other.digest(&order("a")));
        let mut other = preview.clone();
        other.base.push('!');
        assert_ne!(preview.digest(&order("a")), other.digest(&order("a")));
    }
}
