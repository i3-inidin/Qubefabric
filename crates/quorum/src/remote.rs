//! Asks the local authority, which runs as a service of its own.

use qf_login::{Account, Accounts};
use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure, Id};
use serde::{Deserialize, Serialize};

use crate::state::{Change, State};

/// What the service `qf-local` can be asked.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Question {
    /// The confirmed state.
    Read,
    /// A change. Only root may ask for it.
    Change(Change),
}

/// Reads the confirmed state.
///
/// # Errors
///
/// Fails if there is none, see [`crate::Authority::state`].
pub fn read() -> Result<State, Failure> {
    call(Service::Local, &Question::Read)
}

/// Changes the state and returns the new one.
///
/// # Errors
///
/// See [`crate::Authority::change`].
pub fn change(change: Change) -> Result<State, Failure> {
    call(Service::Local, &Question::Change(change))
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
            .and_then(Account::from_record)
    }
}
