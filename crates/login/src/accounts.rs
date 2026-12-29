//! The people who may sign in.

use qf_crypto::PublicKey;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

/// A person who may sign in.
#[derive(Debug, Clone)]
pub struct Account {
    /// Name of the account.
    pub name: Id,
    /// Public part of the personal key.
    pub key: PublicKey,
    /// Names of the roles this person holds and may activate.
    pub roles: Vec<String>,
}

/// An account as stored and sent. It contains no secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountRecord {
    name: String,
    public_key: String,
    roles: Vec<String>,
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
        })
    }
}

impl AccountRecord {
    /// Name of the account.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}
