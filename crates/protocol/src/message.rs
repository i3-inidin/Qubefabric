//! What can be said.

use qf_crypto::join;
use qf_types::Failure;
use serde::{Deserialize, Serialize};

use crate::order::{Order, Preview};
use crate::proof::{Assertion, Proof, Registration, Voucher};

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

impl Greeting {
    /// What the signature of a message covers. A connection can carry several, and each
    /// of them has its own number. So none is accepted twice.
    #[must_use]
    pub fn of(&self, number: u64) -> String {
        match number {
            0 => self.nonce.clone(),
            number => format!("{}.{number}", self.nonce),
        }
    }
}

/// What a client says.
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
    /// Asks which identity service people can use for signing in.
    External,
    /// Opens a session with its answer.
    SignInExternal {
        /// The random number.
        challenge: String,
        /// Public key of the new session, as browsers export it.
        session_key: Vec<u8>,
        /// Obtained for [`passkey_content`].
        voucher: Voucher,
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
    /// Ends a role before its time.
    EndRole {
        /// Name of the role. Without it, all of them end.
        role: Option<String>,
    },
    /// Shows what a Cube is doing.
    Status {
        /// Name of the Cube.
        cube: String,
    },
    /// Shows the manifest of the latest run of a Cube.
    Manifest {
        /// Name of the Cube.
        cube: String,
    },
    /// Shows what a Cube has written to its output.
    Output {
        /// Name of the Cube.
        cube: String,
        /// How many lines.
        last: u32,
        /// Only lines with this text. Empty: all of them.
        find: String,
    },
    /// Shows which commands people have run in a Cube, and what those have said.
    Commands {
        /// Name of the Cube.
        cube: String,
        /// How many lines.
        last: u32,
    },
    /// Shows weaknesses and newer versions of the image of a Cube, and what happens by
    /// itself.
    Care {
        /// Name of the Cube.
        cube: String,
        /// All weaknesses as data.
        #[serde(default)]
        data: bool,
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
    /// Shows the identity service and whom it lets in.
    External,
    /// What has changed on the screen of a virtual machine, as JSON.
    Screen {
        /// Name of the Cube.
        cube: String,
        /// What the latest answer has said about it. Empty: nothing was seen yet.
        #[serde(default)]
        seen: String,
        /// Whether the answer may take a few seconds if nothing changes.
        #[serde(default)]
        wait: bool,
    },
    /// Uses its keyboard and mouse. Needs the role for commands.
    Press {
        /// Name of the Cube.
        cube: String,
        /// Keys, buttons and places, as JSON.
        acts: String,
    },
    /// What this person has asked the assistant, and its answers.
    Assistant {
        /// All of it as data. Otherwise the latest one.
        data: bool,
    },
    /// Asks the assistant. Its answer comes later.
    Ask {
        /// The question.
        question: String,
        /// The Cube that it is about. Empty: none of them.
        cube: String,
        /// Whether the model may read what this Cube has written.
        output: bool,
    },
    /// Does not wait for its answer any more.
    CancelAnswer,
    /// Deletes one's own questions and the answers.
    ForgetAnswers,
    /// Shows how the connection to the KMS is doing.
    Kms,
    /// Shows the certificate of this server for the KMS.
    KmsCertificate,
    /// Lists all volumes.
    Volumes,
    /// Lists the names of all secrets.
    Secrets,
    /// Lists the images that the server has fetched.
    Images,
    /// Shows who is told when something is wrong, and what is.
    Alerts,
    /// Shows when backups are made, and lists them.
    Backups,
    /// The same list as data.
    BackupList,
    /// The folder for backups and logs, and the disks of the server, as data.
    Storage,
    /// The same for people, with partitions and what they are used for.
    Spaces,
    /// Lists updates that are not over, and the maintenance window.
    Updates,
    /// Shows how the server itself is doing.
    Server,
    /// Everything a user interface shows at a glance, as data.
    Overview,
    /// How much was used during the last day, as data.
    Usage {
        /// Name of the Cube. Without it, the whole server is meant.
        cube: Option<String>,
    },
    /// What an image folder contains, as data.
    Image {
        /// Absolute path on the server.
        folder: String,
    },
    /// Settings for a Cube, made from what a fetched image says, as data.
    Suggest {
        /// Digest of the image.
        image: String,
        /// Name for the Cube. Empty: that of the image.
        name: String,
    },
    /// The latest entries of the audit, as data.
    Entries {
        /// How many.
        last: u32,
        /// Only entries with this text. Empty: all of them.
        find: String,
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
