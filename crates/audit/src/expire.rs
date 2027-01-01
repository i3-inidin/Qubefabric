//! Old entries leave the audit if the administrator has decided so.
//!
//! Only whole files go, always the oldest ones first. What the next entry has to
//! refer to is noted before, so the rest of the chain can still be checked.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::PoisonError;

use qf_crypto::digest;
use qf_service::store;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::entry::Line;
use crate::store::{Audit, Chain, files};

/// Lies in the original folder, also if the audit was moved.
const BEGINNING: &str = "beginning";
const WHAT: &str = "cannot remove old entries of the audit";
/// So many entries are handed out at once.
const PART: usize = 500;

/// What the oldest entry that is still there has to refer to.
pub(crate) fn beginning(home: &Path) -> Result<Chain, Failure> {
    let what = "the beginning of the audit";
    match fs::read(home.join(BEGINNING)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Chain::default()),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, what)?;
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, what)
        }
    }
}

impl Audit {
    /// Removes files that only contain entries from before this time and, if it is
    /// given, none after this number. Returns how many entries are gone.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read or removed.
    pub fn expire(&self, before: u64, up_to: Option<u64>) -> Result<u64, Failure> {
        let _moving = self.moving.lock().unwrap_or_else(PoisonError::into_inner);
        let (folder, present) = {
            let end = self.end();
            (end.folder.clone(), end.path.clone())
        };
        let (mut chain, mut old) = (beginning(&self.home)?, Vec::new());
        let first = chain.number;
        for path in files(&folder)? {
            if path == present {
                break;
            }
            let data = fs::read(&path).or_fail(ErrorCode::Unavailable, WHAT)?;
            // A file without entries is left by a service that only started.
            if let Some((row, line)) = data.split(|&byte| byte == b'\n').rev().find_map(parse) {
                if line.time >= before || up_to.is_some_and(|number| line.number > number) {
                    break;
                }
                chain = Chain {
                    number: line.number + 1,
                    previous: digest(row).to_string(),
                };
            }
            old.push(path);
        }
        if old.is_empty() {
            return Ok(0);
        }
        let data = serde_json::to_vec(&chain).or_fail(ErrorCode::Invalid, WHAT)?;
        store(&self.home.join(BEGINNING), &data).or_fail(ErrorCode::Unavailable, WHAT)?;
        old.iter()
            .try_for_each(fs::remove_file)
            .and_then(|()| File::open(&folder)?.sync_all())
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        Ok(chain.number.saturating_sub(first))
    }

    /// The entries after this number, oldest first. There may be more.
    ///
    /// # Errors
    ///
    /// Fails if the files cannot be read.
    pub fn after(&self, number: u64) -> Result<Vec<Line>, Failure> {
        let folder = self.end().folder.clone();
        let mut found: Vec<Line> = Vec::new();
        for path in files(&folder)?.iter().rev() {
            let data = fs::read(path).or_fail(ErrorCode::Unavailable, "cannot read the audit")?;
            let lines = data.split(|&byte| byte == b'\n').filter_map(parse);
            let mut lines: Vec<Line> = lines.map(|(_, line)| line).collect();
            let complete = lines.first().is_some_and(|line| line.number <= number);
            lines.retain(|line| line.number > number);
            lines.append(&mut found);
            found = lines;
            // Nobody needs more than the oldest of them.
            found.truncate(PART);
            if complete {
                break;
            }
        }
        Ok(found)
    }
}

fn parse(row: &[u8]) -> Option<(&[u8], Line)> {
    Some((row, serde_json::from_slice(row).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{Entry, Step};
    use crate::store::Journal;

    fn event(action: &str) -> Entry {
        Entry {
            actor: "kim".to_owned(),
            action: action.to_owned(),
            target: "web".to_owned(),
            order: String::new(),
            step: Step::Done,
            detail: String::new(),
        }
    }

    #[test]
    fn old_entries_go_and_the_rest_stays_complete() {
        let name = format!("qf-expire-{}", std::process::id());
        let home = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&home);
        for action in ["one", "two", "three"] {
            let audit = Audit::open(&home).unwrap();
            audit.record(event(action)).unwrap();
            audit.record(event(action)).unwrap();
        }
        let audit = Audit::open(&home).unwrap();
        audit.record(event("four")).unwrap();
        let numbers = |lines: Vec<Line>| lines.iter().map(|line| line.number).collect::<Vec<_>>();
        assert_eq!(numbers(audit.after(3).unwrap()), [4, 5, 6, 7]);
        // Nothing is that old.
        assert_eq!(audit.expire(1, None).unwrap(), 0);
        // The third file contains an entry that has to stay.
        assert_eq!(audit.expire(u64::MAX, Some(5)).unwrap(), 4);
        let reading = audit.read(10).unwrap();
        assert!(reading.damage.is_empty(), "{:?}", reading.damage);
        assert_eq!((reading.total, reading.removed), (3, 4));
        // The present file always stays.
        assert_eq!(audit.expire(u64::MAX, None).unwrap(), 2);
        drop(audit);
        let audit = Audit::open(&home).unwrap();
        audit.record(event("five")).unwrap();
        let reading = audit.read(10).unwrap();
        assert!(reading.damage.is_empty(), "{:?}", reading.damage);
        assert_eq!((reading.total, reading.removed), (2, 6));
        fs::remove_dir_all(&home).unwrap();
    }
}
