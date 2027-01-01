//! Asks the audit, which runs as a service of its own.

use std::path::{Path, PathBuf};

use qf_service::{Service, call, call_and_wait};
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use crate::entry::{Entry, Line};
use crate::store::{Audit, Journal, Reading};

/// What the service `qf-audit` can be asked. Changing entries is not among it, for
/// anybody.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Question {
    /// Stores an entry.
    Record(Entry),
    /// Checks everything and returns this many of the latest entries that contain
    /// this text.
    Search(usize, String),
    /// All entries about the order of this name.
    Order(String),
    /// Orders whose end was never recorded.
    Unfinished,
    /// Tries to write to the disk.
    Probe,
    /// Moves everything to this folder. Only the helper with root rights may ask.
    Move(PathBuf),
    /// The next entries after this number.
    After(u64),
    /// Removes entries from before this time that are not after this number. Only
    /// the helper with root rights may ask.
    Expire(u64, Option<u64>),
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
    /// The disk can be written.
    Writable,
    /// Everything was moved. Names what was left at the earlier place.
    Moved(Option<String>),
    /// Some entries, oldest first.
    Lines(Vec<Line>),
    /// So many entries are gone.
    Expired(u64),
}

/// Answers a question from the files of the audit.
///
/// # Errors
///
/// Fails if the files cannot be read or written.
pub fn answer(audit: &Audit, caller: Service, question: Question) -> Result<Reply, Failure> {
    match question {
        Question::Record(entry) => audit.record(entry).map(|()| Reply::Recorded),
        Question::Search(last, find) => audit.search(last, &find).map(Reply::Reading),
        Question::Order(name) => audit.order(&name).map(Reply::Order),
        Question::Unfinished => audit.unfinished().map(Reply::Unfinished),
        Question::Probe => audit.probe().map(|()| Reply::Writable),
        Question::Move(to) if caller == Service::Host => audit.relocate(&to).map(Reply::Moved),
        Question::After(number) => audit.after(number).map(Reply::Lines),
        Question::Expire(before, up_to) if caller == Service::Host => {
            audit.expire(before, up_to).map(Reply::Expired)
        }
        Question::Move(_) | Question::Expire(..) => {
            Err(Failure::new(ErrorCode::Denied, "not for this service"))
        }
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

    fn search(&self, last: usize, find: &str) -> Result<Reading, Failure> {
        match call(Service::Audit, &Question::Search(last, find.to_owned()))? {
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

/// Asks the service to try whether it can write.
///
/// # Errors
///
/// Fails if it cannot, or if it does not answer.
pub fn probe() -> Result<(), Failure> {
    match call(Service::Audit, &Question::Probe)? {
        Reply::Writable => Ok(()),
        _ => Err(unexpected()),
    }
}

/// Asks the service to move the audit, however long that takes. Returns what
/// was left at the earlier place.
///
/// # Errors
///
/// Fails if it stays where it is.
pub fn move_to(folder: &Path) -> Result<Option<String>, Failure> {
    match call_and_wait(Service::Audit, &Question::Move(folder.to_owned()))? {
        Reply::Moved(left) => Ok(left),
        _ => Err(unexpected()),
    }
}

/// The next entries after this number, oldest first.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn after(number: u64) -> Result<Vec<Line>, Failure> {
    match call(Service::Audit, &Question::After(number))? {
        Reply::Lines(lines) => Ok(lines),
        _ => Err(unexpected()),
    }
}

/// Removes entries from before this time. If a number is given, those after it
/// stay. Returns how many are gone.
///
/// # Errors
///
/// Fails if they cannot be removed.
pub fn expire(before: u64, up_to: Option<u64>) -> Result<u64, Failure> {
    match call_and_wait(Service::Audit, &Question::Expire(before, up_to))? {
        Reply::Expired(count) => Ok(count),
        _ => Err(unexpected()),
    }
}

fn unexpected() -> Failure {
    Failure::new(ErrorCode::UnknownOutcome, "unexpected answer of the audit")
}
