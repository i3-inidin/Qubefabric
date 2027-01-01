//! People who have proven themselves at the identity service, but are not known here.

use std::path::PathBuf;

use qf_login::Person;
use qf_types::{Failure, now};
use serde::{Deserialize, Serialize};

use crate::care::{load, save};

/// More of them help nobody.
const MOST: usize = 20;

/// Somebody who has tried to sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Visitor {
    /// Their name at the service, which never changes.
    pub subject: String,
    /// One for people to read.
    pub name: String,
    pub at: u64,
}

fn file() -> PathBuf {
    super::place().join("waiting.json")
}

/// The latest ones come first.
pub fn all() -> Result<Vec<Visitor>, Failure> {
    Ok(load(&file())?.unwrap_or_default())
}

pub fn add(person: &Person) -> Result<(), Failure> {
    let mut all = all()?;
    all.retain(|one| one.subject != person.subject);
    let visitor = Visitor {
        subject: person.subject.clone(),
        name: person.name.clone(),
        at: now(),
    };
    all.insert(0, visitor);
    all.truncate(MOST);
    save(&file(), &all)
}

pub fn remove(subject: &str) -> Result<(), Failure> {
    let mut all = all()?;
    all.retain(|one| one.subject != subject);
    save(&file(), &all)
}

pub fn clear() {
    let _ = std::fs::remove_file(file());
}
