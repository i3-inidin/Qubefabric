//! Asks the audit, which runs as a service of its own.

use qf_service::{Service, call};
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use crate::entry::{Entry, Line};
use crate::store::{Audit, Journal, Reading};

/// What the service `qf-audit` can be asked. Changing or deleting is not among
/// it, for anybody.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Question {
    /// Stores an entry.
    Record(Entry),
    /// Checks everything and returns this many of the latest entries.
    Read(usize),
    /// All entries about the order of this name.
    Order(String),
    /// Orders whose end was never recorded.
    Unfinished,
}

/// Its answers, in the same order.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Reply {
    /// The entry is safe.
    Recorded,
    /// What was found.
    Reading(Reading),
    /// The entries about one order.
    Order(Vec<Line>),
    /// The open orders.
    Unfinished(Vec<Entry>),
}

/// Answers a question from the files of the audit.
///
/// # Errors
///
/// Fails if the files cannot be read or written.
pub fn answer(audit: &Audit, question: Question) -> Result<Reply, Failure> {
    match question {
        Question::Record(entry) => audit.record(entry).map(|()| Reply::Recorded),
        Question::Read(last) => audit.read(last).map(Reply::Reading),
        Question::Order(name) => audit.order(&name).map(Reply::Order),
        Question::Unfinished => audit.unfinished().map(Reply::Unfinished),
    }
}

/// The audit as seen by other services.
#[derive(Debug, Clone, Copy)]
pub struct Writer;

impl Journal for Writer {
    fn record(&self, entry: Entry) -> Result<(), Failure> {
        match call(Service::Audit, &Question::Record(entry))? {
            Reply::Recorded => Ok(()),
            _ => Err(unexpected()),
        }
    }

    fn read(&self, last: usize) -> Result<Reading, Failure> {
        match call(Service::Audit, &Question::Read(last))? {
            Reply::Reading(reading) => Ok(reading),
            _ => Err(unexpected()),
        }
    }

    fn order(&self, name: &str) -> Result<Vec<Line>, Failure> {
        match call(Service::Audit, &Question::Order(name.to_owned()))? {
            Reply::Order(lines) => Ok(lines),
            _ => Err(unexpected()),
        }
    }

    fn unfinished(&self) -> Result<Vec<Entry>, Failure> {
        match call(Service::Audit, &Question::Unfinished)? {
            Reply::Unfinished(entries) => Ok(entries),
            _ => Err(unexpected()),
        }
    }
}

fn unexpected() -> Failure {
    Failure::new(ErrorCode::UnknownOutcome, "unexpected answer of the audit")
}
