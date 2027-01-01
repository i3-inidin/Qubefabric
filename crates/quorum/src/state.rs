//! What is confirmed, and how it may change.

use qf_capability::{Connection, Entry, Exit, Port, Site};
use qf_crypto::{Fingerprint, PublicKey};
use qf_login::{ADMINISTERING, AccountRecord, Group, Passkey, Service};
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
    /// Which Cubes may go where on the internet.
    #[serde(default)]
    pub exits: Vec<Exit>,
    /// Which ports of the server lead to a Cube.
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// The websites of this server.
    #[serde(default)]
    pub sites: Vec<Site>,
    /// The name under which the web interface is reached from the internet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The identity service that may vouch for people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<Box<Service>>,
}

/// A change of the state. Nothing else can be changed.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    /// Forgets all accounts, keys, connections and websites. This account is the only one from now on.
    StartOver(AccountRecord),
    /// Accepts images signed with this key, given as PEM.
    TrustKey(String),
    /// No longer accepts images signed with the key of this name.
    DistrustKey(String),
    /// Permits a connection.
    Allow(Connection),
    /// No longer permits it.
    Withdraw(Connection),
    /// Lets a Cube go somewhere on the internet.
    AllowExit(Exit),
    /// No longer lets it.
    WithdrawExit(Exit),
    /// Opens a port of the server to the internet.
    Open(Entry),
    /// Closes it.
    Close(Port),
    /// Publishes a website.
    AddSite(Site),
    /// Changes where its pages come from and how it treats its visitors.
    ShapeSite(Site),
    /// Takes the website of this name down.
    RemoveSite(String),
    /// Decides under which name the web interface is reached from the internet.
    /// Passkeys for another one are removed.
    SetAddress(Option<String>),
    /// Lets a further person sign in.
    AddAccount(AccountRecord),
    /// No longer lets this account sign in.
    RemoveAccount(String),
    /// Lets the account of this name hold exactly these roles.
    SetRoles(String, Vec<String>),
    /// Replaces its personal key. The public part is given as PEM.
    ReplaceKey(String, String),
    /// Adds a passkey to the account of this name.
    AddPasskey(String, Passkey),
    /// Removes the passkey of the second name from the account of the first.
    RemovePasskey(String, String),
    /// Decides which identity service may vouch for people, if any.
    SetService(Option<Box<Service>>),
    /// Lets the members of this group in.
    SetGroup(Group),
    /// No longer lets them in.
    RemoveGroup(String),
    /// Lets somebody in for whom the service vouches, into a new account or the one of
    /// this name.
    LetIn(AccountRecord),
    /// Lets in whoever belongs to these groups, or no longer, if there are none.
    SeeMember(AccountRecord),
    /// The service no longer vouches for this account.
    Unlink(String),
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
                next.exits.clear();
                next.entries.clear();
                next.sites.clear();
                next.address = None;
                next.service = None;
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
            Change::AllowExit(exit) => next.allow_exit(exit)?,
            Change::WithdrawExit(exit) => next.withdraw_exit(&exit)?,
            Change::Open(entry) => next.open(entry)?,
            Change::Close(port) => next.close(port)?,
            Change::AddSite(site) => next.add_site(site)?,
            Change::ShapeSite(site) => next.shape_site(site)?,
            Change::RemoveSite(name) => next.remove_site(&name)?,
            Change::SetAddress(address) => {
                for account in &mut next.accounts {
                    account.passkeys.retain(|one| one.fits(address.as_deref()));
                }
                next.address = address;
            }
            Change::AddAccount(account) => {
                if self.accounts.iter().any(|one| one.name() == account.name()) {
                    let text = format!("there is an account {} already", account.name());
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                next.accounts.push(account);
            }
            Change::RemoveAccount(name) => {
                next.account(&name)?;
                next.accounts.retain(|one| one.name() != name);
                next.expect_administrator()?;
            }
            Change::SetRoles(name, roles) => {
                next.own_account(&name)?.roles = roles;
                next.expect_administrator()?;
            }
            Change::ReplaceKey(name, key) => {
                next.own_account(&name)?.replace_key(key)?;
            }
            change @ (Change::SetService(_)
            | Change::SetGroup(_)
            | Change::RemoveGroup(_)
            | Change::LetIn(_)
            | Change::SeeMember(_)
            | Change::Unlink(_)) => next.change_people(change)?,
            Change::AddPasskey(name, passkey) => {
                let known = |one: &AccountRecord| one.passkeys.iter().any(|p| p.id == passkey.id);
                if self.accounts.iter().any(known) {
                    let text = "this passkey belongs to an account already";
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                let account = next.own_account(&name)?;
                if account.passkeys.iter().any(|one| one.name == passkey.name) {
                    let text = format!("there is a passkey {} already", passkey.name);
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                account.passkeys.push(passkey);
            }
            Change::RemovePasskey(name, passkey) => {
                let account = next.account(&name)?;
                let count = account.passkeys.len();
                account.passkeys.retain(|one| one.name != passkey);
                if account.passkeys.len() == count {
                    let text = format!("{name} has no passkey {passkey}");
                    return Err(Failure::new(ErrorCode::Invalid, text));
                }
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

    pub(crate) fn expect_administrator(&self) -> Result<(), Failure> {
        if self.accounts.iter().any(AccountRecord::administers) {
            return Ok(());
        }
        let text = format!("nobody else with a personal key holds the role {ADMINISTERING}");
        Err(Failure::new(ErrorCode::Conflict, text))
    }

    pub(crate) fn account(&mut self, name: &str) -> Result<&mut AccountRecord, Failure> {
        let mut accounts = self.accounts.iter_mut();
        accounts.find(|one| one.name() == name).ok_or_else(|| {
            let text = format!("there is no account {name}");
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    fn position(&self, name: &Fingerprint) -> Result<Option<usize>, Failure> {
        let keys = self.keys()?;
        Ok(keys.iter().position(|key| key.fingerprint() == *name))
    }
}
