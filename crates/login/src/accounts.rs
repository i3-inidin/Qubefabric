//! The people who may sign in.

use qf_crypto::{PublicKey, Purpose};
use qf_protocol::Proof;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::passkey::Passkey;
use crate::sessions::Factor;

/// The role that decides about accounts. Somebody must always hold it.
pub const ADMINISTERING: &str = "accounts";

/// A person who may sign in.
#[derive(Debug, Clone)]
pub struct Account {
    /// Name of the account.
    pub name: Id,
    /// Public part of the personal key.
    pub key: PublicKey,
    /// Names of the roles this person holds and may activate.
    pub roles: Vec<String>,
    /// Further ways to prove who they are.
    pub passkeys: Vec<Passkey>,
}

/// An account as stored and sent. It contains no secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountRecord {
    name: String,
    public_key: String,
    /// Names of the roles.
    pub roles: Vec<String>,
    /// The passkeys.
    pub passkeys: Vec<Passkey>,
}

/// Knows all accounts of this server.
pub trait Accounts: Send + Sync {
    /// Reads an account. It is read anew for every request, so a removed
    /// account loses its access at once.
    ///
    /// # Errors
    ///
    /// `Denied` if there is no such account.
    fn find(&self, name: &Id) -> Result<Account, Failure>;

    /// Finds the account a passkey belongs to.
    ///
    /// # Errors
    ///
    /// `Denied` if there is none.
    fn owner(&self, passkey: &[u8]) -> Result<Account, Failure>;

    /// The name under which the web interface is reached from the internet, if any.
    ///
    /// # Errors
    ///
    /// Fails if nobody knows at the moment.
    fn address(&self) -> Result<Option<String>, Failure>;
}

impl Account {
    /// The form in which it is stored and sent.
    ///
    /// # Errors
    ///
    /// Fails if the key cannot be written down.
    pub fn to_record(&self) -> Result<AccountRecord, Failure> {
        let public_key = String::from_utf8(self.key.to_pem()?);
        Ok(AccountRecord {
            name: self.name.to_string(),
            public_key: public_key.or_fail(ErrorCode::Invalid, "public key")?,
            roles: self.roles.clone(),
            passkeys: self.passkeys.clone(),
        })
    }

    /// Reads it back.
    ///
    /// # Errors
    ///
    /// Fails if a part of it is damaged.
    pub fn from_record(record: &AccountRecord) -> Result<Self, Failure> {
        Ok(Self {
            name: Id::parse(&record.name).or_fail(ErrorCode::Invalid, "account name")?,
            key: PublicKey::from_pem(record.public_key.as_bytes())?,
            roles: record.roles.clone(),
            passkeys: record.passkeys.clone(),
        })
    }

    /// Checks a proof for exactly this content and says what it was made with.
    #[must_use]
    pub fn verify(&self, purpose: Purpose, content: &[u8], proof: &Proof) -> Option<Factor> {
        match proof {
            Proof::Key(signature) => self
                .key
                .verify(purpose, content, signature)
                .then(|| Factor::Key(self.key.fingerprint())),
            Proof::Passkey(proof) => self
                .passkeys
                .iter()
                .any(|passkey| passkey.verify(purpose, content, proof))
                .then(|| Factor::Passkey(proof.id.clone())),
        }
    }

    /// Whether what a session was opened with still belongs to this account.
    #[must_use]
    pub fn has(&self, factor: &Factor) -> bool {
        match factor {
            Factor::Key(name) => self.key.fingerprint() == *name,
            Factor::Passkey(id) => self.passkeys.iter().any(|passkey| passkey.id == *id),
        }
    }
}

impl AccountRecord {
    /// Name of the account.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Uses another personal key from now on.
    ///
    /// # Errors
    ///
    /// Fails if it is none, or the same as before.
    pub fn replace_key(&mut self, pem: String) -> Result<(), Failure> {
        let key = PublicKey::from_pem(pem.as_bytes())?;
        let present = PublicKey::from_pem(self.public_key.as_bytes())?;
        if key.fingerprint() == present.fingerprint() {
            let text = "this is the key in use already";
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        self.public_key = pem;
        Ok(())
    }
}
