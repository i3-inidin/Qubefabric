//! What is confirmed, and how it may change.

use qf_capability::Connection;
use qf_crypto::{Fingerprint, PublicKey};
use qf_login::AccountRecord;
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

/// The confirmed state of this server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct State {
    /// Random name of this server. It stays the same until a state is lost or
    /// can no longer be confirmed.
    pub host: String,
    /// Increases whenever the authority begins anew. Rights from an earlier
    /// epoch do not count any more.
    pub epoch: u64,
    /// Number of changes so far.
    pub revision: u64,
    /// Whether a reset to an older state would be noticed.
    pub protected: bool,
    /// Everybody who may sign in.
    pub accounts: Vec<AccountRecord>,
    /// Public keys whose signatures count for images, as PEM.
    pub image_keys: Vec<String>,
    /// Who may reach whom. Everything else is refused.
    pub connections: Vec<Connection>,
}

/// A change of the state. Nothing else can be changed.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    /// Forgets all accounts, keys and connections. This account is the only one from now on.
    StartOver(AccountRecord),
    /// Accepts images signed with this key, given as PEM.
    TrustKey(String),
    /// No longer accepts images signed with the key of this name.
    DistrustKey(String),
    /// Permits a connection.
    Allow(Connection),
    /// No longer permits it.
    Withdraw(Connection),
}

impl State {
    /// The keys whose signatures count for images.
    ///
    /// # Errors
    ///
    /// Fails if one of them is damaged. A doubtful list is not used at all.
    pub fn keys(&self) -> Result<Vec<PublicKey>, Failure> {
        let keys = self.image_keys.iter();
        keys.map(|pem| PublicKey::from_pem(pem.as_bytes()))
            .collect()
    }

    /// The state after a change. This one remains as it is.
    pub(crate) fn after(&self, change: Change) -> Result<Self, Failure> {
        let mut next = self.clone();
        match change {
            Change::StartOver(account) => {
                next.accounts = vec![account];
                next.image_keys.clear();
                next.connections.clear();
                next.epoch += 1;
            }
            Change::TrustKey(pem) => {
                let name = PublicKey::from_pem(pem.as_bytes())?.fingerprint();
                if self.position(&name)?.is_some() {
                    let text = format!("the key {name} is trusted already");
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                next.image_keys.push(pem);
            }
            Change::DistrustKey(name) => {
                let name = Fingerprint::parse(&name)?;
                let position = self.position(&name)?.ok_or_else(|| {
                    let text = format!("the key {name} is not trusted here");
                    Failure::new(ErrorCode::Invalid, text)
                })?;
                next.image_keys.remove(position);
            }
            Change::Allow(connection) => {
                if next.connections.contains(&connection) {
                    let text = format!("{connection} is allowed already");
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                next.connections.push(connection);
                next.connections.sort();
            }
            Change::Withdraw(connection) => {
                let count = next.connections.len();
                next.connections.retain(|other| *other != connection);
                if next.connections.len() == count {
                    let text = format!("{connection} is not allowed anyway");
                    return Err(Failure::new(ErrorCode::Invalid, text));
                }
            }
        }
        next.revision += 1;
        Ok(next)
    }

    fn position(&self, name: &Fingerprint) -> Result<Option<usize>, Failure> {
        let keys = self.keys()?;
        Ok(keys.iter().position(|key| key.fingerprint() == *name))
    }
}
