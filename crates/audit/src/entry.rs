//! What the audit remembers about an event.

use serde::{Deserialize, Serialize};

/// How far an event has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// An order was confirmed and is about to take effect.
    Confirmed,
    /// It succeeded.
    Done,
    /// It did not succeed.
    Failed,
    /// It was not permitted. Nothing happened.
    Refused,
    /// Nobody knows how it ended.
    Unclear,
}

/// An event. It must not contain secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The account, or `server` for the service itself.
    pub actor: String,
    /// What was to happen.
    pub action: String,
    /// What it was about.
    pub target: String,
    /// Connects the entries of one order. Empty for events without an order.
    pub order: String,
    /// How far it has come.
    pub step: Step,
    /// Further explanation.
    pub detail: String,
}

impl Entry {
    /// Whether one of its texts contains this one, given in lowercase.
    pub(crate) fn contains(&self, find: &str) -> bool {
        let texts = [&self.actor, &self.action, &self.target, &self.detail];
        let mut texts = texts.into_iter();
        texts.any(|text| text.to_lowercase().contains(find))
    }
}

/// An entry with its place in the chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    /// Consecutive number.
    pub number: u64,
    /// Seconds since 1970, by the clock of the server.
    pub time: u64,
    /// Checksum of the previous line.
    pub previous: String,
    /// The event.
    pub entry: Entry,
}
