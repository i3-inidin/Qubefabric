//! The people who may sign in.

use qf_crypto::{PublicKey, Purpose};
use qf_protocol::Proof;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::external::{External, Service};
use crate::passkey::Passkey;
use crate::sessions::Factor;

/// The role that decides about accounts. Somebody must always hold it.
pub const ADMINISTERING: &str = "accounts";

/// A person who may sign in.
#[derive(Debug, Clone)]
pub struct Account {
    /// Name of the account.
    pub name: Id,
    /// Public part of the personal key. Whoever only comes through an identity service
    /// has none.
    pub key: Option<PublicKey>,
    /// Names of the roles this person holds and may activate.
    pub roles: Vec<String>,
    /// Further ways to prove who they are.
    pub passkeys: Vec<Passkey>,
    /// Who they are at the identity service, if that may vouch for them.
    pub external: Option<External>,
}

/// An account as stored and sent. It contains no secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountRecord {
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    public_key: String,
    /// Names of the roles.
    pub roles: Vec<String>,
    /// The passkeys.
    pub passkeys: Vec<Passkey>,
    /// Who it is at an identity service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<External>,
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

    /// The identity service that may vouch for people, if any.
    ///
    /// # Errors
    ///
    /// Fails if nobody knows at the moment.
    fn service(&self) -> Result<Option<Service>, Failure>;
}

impl Account {
    /// The form in which it is stored and sent.
    ///
    /// # Errors
    ///
    /// Fails if the key cannot be written down.
    pub fn to_record(&self) -> Result<AccountRecord, Failure> {
        let public_key = match &self.key {
            Some(key) => {
                String::from_utf8(key.to_pem()?).or_fail(ErrorCode::Invalid, "public key")?
            }
            None => String::new(),
        };
        Ok(AccountRecord {
            name: self.name.to_string(),
            public_key,
            roles: self.roles.clone(),
            passkeys: self.passkeys.clone(),
            external: self.external.clone(),
        })
    }

    /// Reads it back. `service` is the identity service that counts at present: nobody
    /// gets in or keeps a role through a former one.
    ///
    /// # Errors
    ///
    /// Fails if a part of it is damaged.
    pub fn from_record(record: &AccountRecord, service: Option<&Service>) -> Result<Self, Failure> {
        let external = record.external.as_ref().filter(|external| {
            let issuer = service.map(|service| &service.issuer);
            issuer == Some(&external.issuer)
        });
        let roles = match (record.groups(), external) {
            (None, _) => record.roles.clone(),
            (Some(groups), Some(_)) => service.map_or_else(Vec::new, |one| one.roles(groups)),
            (Some(_), None) => Vec::new(),
        };
        let key = match record.public_key.as_str() {
            "" => None,
            pem => Some(PublicKey::from_pem(pem.as_bytes())?),
        };
        Ok(Self {
            name: Id::parse(&record.name).or_fail(ErrorCode::Invalid, "account name")?,
            key,
            roles,
            passkeys: record.passkeys.clone(),
            external: external.cloned(),
        })
    }

    /// Checks a proof for exactly this content and says what it was made with.
    #[must_use]
    pub fn verify(&self, purpose: Purpose, content: &[u8], proof: &Proof) -> Option<Factor> {
        match proof {
            Proof::Key(signature) => self
                .key
                .as_ref()
                .filter(|key| key.verify(purpose, content, signature))
                .map(|key| Factor::Key(key.fingerprint())),
            Proof::Passkey(proof) => self
                .passkeys
                .iter()
                .any(|passkey| passkey.verify(purpose, content, proof))
                .then(|| Factor::Passkey(proof.id.clone())),
            // Only the identity service can tell.
            Proof::External(_) => None,
        }
    }

    /// Name of the personal key, for people.
    #[must_use]
    pub fn key_name(&self) -> String {
        let key = self.key.as_ref();
        key.map_or_else(|| "none".to_owned(), |key| key.fingerprint().to_string())
    }

    /// Whether what a session was opened with still belongs to this account.
    #[must_use]
    pub fn has(&self, factor: &Factor) -> bool {
        match factor {
            Factor::Key(name) => {
                let key = self.key.as_ref();
                key.is_some_and(|key| key.fingerprint() == *name)
            }
            Factor::Passkey(id) => self.passkeys.iter().any(|passkey| passkey.id == *id),
            Factor::External(subject) => {
                let external = self.external.as_ref();
                external.is_some_and(|one| one.subject == *subject)
            }
        }
    }
}

impl AccountRecord {
    /// Name of the account.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The account of somebody who comes through an identity service.
    #[must_use]
    pub fn outside(name: &Id, external: External, roles: Vec<String>) -> Self {
        Self {
            name: name.to_string(),
            public_key: String::new(),
            roles,
            passkeys: Vec::new(),
            external: Some(external),
        }
    }

    /// Whether it decides about accounts, and can do so without any other service.
    #[must_use]
    pub fn administers(&self) -> bool {
        self.has_key() && self.roles.iter().any(|role| role == ADMINISTERING)
    }

    /// Whether there is a personal key.
    #[must_use]
    pub fn has_key(&self) -> bool {
        !self.public_key.is_empty()
    }

    /// The groups through which this person got in, unless they were let in themselves.
    #[must_use]
    pub fn groups(&self) -> Option<&[String]> {
        self.external.as_ref()?.groups.as_deref()
    }

    /// Uses another personal key from now on.
    ///
    /// # Errors
    ///
    /// Fails if it is none, or the same as before.
    pub fn replace_key(&mut self, pem: String) -> Result<(), Failure> {
        let key = PublicKey::from_pem(pem.as_bytes())?;
        let present = self.has_key().then_some(self.public_key.as_bytes());
        let present = present.map(PublicKey::from_pem).transpose()?;
        if present.is_some_and(|present| key.fingerprint() == present.fingerprint()) {
            let text = "this is the key in use already";
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        self.public_key = pem;
        Ok(())
    }
}
