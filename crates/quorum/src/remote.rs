//! Asks the local authority, which runs as a service of its own.

use qf_capability::Sheet;
use qf_login::{Account, Accounts};
use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure, Id};
use serde::{Deserialize, Serialize};

use crate::standing::Standing;
use crate::state::{Change, State};

/// What the service `qf-local` can be asked.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Question {
    /// The confirmed state.
    Read,
    /// A fresh signed confirmation of it.
    Standing,
    /// What one run may connect to. Only root may ask for it.
    Sheet {
        /// The service of the run.
        service: Id,
        /// Checksum of its identity.
        identity: String,
    },
    /// A change. Only root may ask for it.
    Change(Change),
}

/// The answer of the service `qf-local`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Reply {
    /// The state, after the change if there was one.
    State(State),
    /// The signed confirmation.
    Standing(Standing),
    /// The permitted connections.
    Sheet(Sheet),
}

/// Reads the confirmed state.
///
/// # Errors
///
/// Fails if there is none, see [`crate::Authority::state`].
pub fn read() -> Result<State, Failure> {
    state(&Question::Read)
}

/// Changes the state and returns the new one.
///
/// # Errors
///
/// See [`crate::Authority::change`].
pub fn change(change: Change) -> Result<State, Failure> {
    state(&Question::Change(change))
}

/// Obtains a fresh confirmation and checks it.
///
/// # Errors
///
/// See [`crate::Authority::standing`] and [`Standing::check`].
pub fn standing() -> Result<Standing, Failure> {
    match call(Service::Local, &Question::Standing)? {
        Reply::Standing(standing) => standing.check().map(|()| standing),
        _ => Err(unexpected()),
    }
}

/// Asks which connections one run of a service may use at this moment.
///
/// # Errors
///
/// See [`crate::Authority::sheet`].
pub fn sheet(service: &Id, identity: &str) -> Result<Sheet, Failure> {
    let question = Question::Sheet {
        service: service.clone(),
        identity: identity.to_owned(),
    };
    match call(Service::Local, &question)? {
        Reply::Sheet(sheet) => Ok(sheet),
        _ => Err(unexpected()),
    }
}

fn state(question: &Question) -> Result<State, Failure> {
    match call(Service::Local, question)? {
        Reply::State(state) => Ok(state),
        _ => Err(unexpected()),
    }
}

fn unexpected() -> Failure {
    let text = "unexpected answer of the local authority";
    Failure::new(ErrorCode::UnknownOutcome, text)
}

/// The confirmed accounts.
#[derive(Debug, Clone, Copy)]
pub struct Registry;

impl Accounts for Registry {
    fn find(&self, name: &Id) -> Result<Account, Failure> {
        let state = read()?;
        let mut accounts = state.accounts.iter();
        accounts
            .find(|account| account.name() == name.as_str())
            .ok_or_else(|| Failure::new(ErrorCode::Denied, "there is no such account"))
            .and_then(|account| Account::from_record(account, state.service.as_deref()))
    }

    fn owner(&self, passkey: &[u8]) -> Result<Account, Failure> {
        let state = read()?;
        let mut accounts = state.accounts.iter();
        accounts
            .find(|account| account.passkeys.iter().any(|one| one.id == passkey))
            .ok_or_else(|| Failure::new(ErrorCode::Denied, "there is no such passkey"))
            .and_then(|account| Account::from_record(account, state.service.as_deref()))
    }

    fn address(&self) -> Result<Option<String>, Failure> {
        Ok(read()?.address)
    }

    fn service(&self) -> Result<Option<qf_login::Service>, Failure> {
        Ok(read()?.service.map(|service| *service))
    }
}
