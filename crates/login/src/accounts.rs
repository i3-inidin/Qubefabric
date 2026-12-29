//! The accounts on this server, one file per account.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    name: String,
    public_key: String,
    roles: Vec<String>,
}

/// All accounts of this server.
#[derive(Debug, Clone)]
pub struct Accounts {
    folder: PathBuf,
}

impl Accounts {
    /// Uses the accounts in this folder. It does not have to exist.
    #[must_use]
    pub const fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Creates the first account. Only the installation does this.
    ///
    /// # Errors
    ///
    /// `Conflict` if there is an account already: a second "first" one would be
    /// a way around the sign-in.
    pub fn create_first(&self, name: &Id, key: &PublicKey, roles: &[&str]) -> Result<(), Failure> {
        let what = "cannot create the account";
        let folder = DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)
            .and_then(|()| fs::read_dir(&self.folder));
        if folder
            .or_fail(ErrorCode::Unavailable, what)?
            .next()
            .is_some()
        {
            let text = "this server already has its first administrator";
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let public_key = String::from_utf8(key.to_pem()?);
        let document = Document {
            name: name.to_string(),
            public_key: public_key.or_fail(ErrorCode::Invalid, what)?,
            roles: roles.iter().map(|&role| role.to_owned()).collect(),
        };
        let data = serde_json::to_vec_pretty(&document).or_fail(ErrorCode::Invalid, what)?;
        // Created at the very first attempt or not at all, never overwritten.
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(self.file(name))
            .and_then(|mut file| {
                file.write_all(&data)?;
                file.sync_all()
            })
            .or_fail(ErrorCode::Unavailable, what)
    }

    /// Reads an account. It is read anew for every request, so a removed
    /// account loses its access at once.
    ///
    /// # Errors
    ///
    /// `Denied` if there is no such account.
    pub fn find(&self, name: &Id) -> Result<Account, Failure> {
        let what = "cannot read the account";
        let data = match fs::read(self.file(name)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(Failure::new(ErrorCode::Denied, "there is no such account"));
            }
            data => data.or_fail(ErrorCode::Unavailable, what)?,
        };
        let document: Document =
            serde_json::from_slice(&data).or_fail(ErrorCode::Unavailable, what)?;
        if document.name != name.as_str() {
            let text = "the account file belongs to another name";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        Ok(Account {
            name: name.clone(),
            key: PublicKey::from_pem(document.public_key.as_bytes())?,
            roles: document.roles,
        })
    }

    fn file(&self, name: &Id) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }
}
