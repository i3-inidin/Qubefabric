//! Who may still come in while a service is about to be stopped.
//!
//! Before an update nobody new is let in, and those who are there may finish. A
//! person can decide to cut off exactly those they were shown.

use qf_types::Id;
use serde::{Deserialize, Serialize};

/// What applies to connections that others open to a service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Door {
    /// Who may come in.
    pub opening: Opening,
    /// Numbers of the connections that have to end now, see [`Caller`].
    pub cut: Vec<u64>,
    /// Whether the service is cut off, in both directions.
    #[serde(default)]
    pub bar: Bar,
}

/// How far a service is cut off from all others, whatever is permitted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Bar {
    /// Not at all.
    #[default]
    None,
    /// No new connections.
    New,
    /// No connections.
    All,
}

/// Who may open new connections, as far as they are permitted at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Opening {
    /// Everybody.
    #[default]
    Everybody,
    /// Other Cubes, but nobody from outside of this server.
    Inside,
    /// Nobody.
    Nobody,
}

/// Somebody with open connections to a service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Caller {
    /// Its name, `internet` for visitors from outside.
    pub from: Id,
    /// The connections. No number is ever used twice for one service, until the
    /// server restarts.
    pub numbers: Vec<u64>,
}

impl Door {
    pub(crate) fn admits(&self, from: &Id) -> bool {
        match self.opening {
            Opening::Everybody => true,
            Opening::Inside => !from.is_internet(),
            Opening::Nobody => false,
        }
    }
}
