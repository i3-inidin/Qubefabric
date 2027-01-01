//! Writes and checks the files of the audit.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use qf_crypto::digest;
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::{Deserialize, Serialize};

use crate::entry::{Entry, Line, Step};
use crate::expire::beginning;
use crate::place::{Copy, current, save_room, switch, use_room};

/// Something that remembers events.
pub trait Journal: Send + Sync {
    /// Stores an entry safely on disk before it returns.
    ///
    /// # Errors
    ///
    /// Fails if that is not certain. The event must then not happen.
    fn record(&self, entry: Entry) -> Result<(), Failure>;

    /// Checks everything and returns the latest entries.
    ///
    /// # Errors
    ///
    /// Fails if the files cannot be read. Damage is part of the answer instead.
    fn read(&self, last: usize) -> Result<Reading, Failure> {
        self.search(last, "")
    }

    /// The same, but only entries that contain a text in any spelling.
    ///
    /// # Errors
    ///
    /// Fails like [`read`](Self::read).
    fn search(&self, last: usize, find: &str) -> Result<Reading, Failure>;

    /// All entries about the order of this name, oldest first.
    ///
    /// # Errors
    ///
    /// Fails if the files cannot be read.
    fn order(&self, name: &str) -> Result<Vec<Line>, Failure>;

    /// Confirmed orders whose end was never recorded.
    ///
    /// # Errors
    ///
    /// Fails if the files cannot be read.
    fn unfinished(&self) -> Result<Vec<Entry>, Failure>;
}

/// What was found in the audit.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reading {
    /// The latest readable entries, oldest first.
    pub lines: Vec<Line>,
    /// Number of all readable entries.
    pub total: usize,
    /// Places where the chain is broken.
    pub damage: Vec<String>,
    /// So many older ones were removed because they had become too old.
    pub removed: u64,
}

const DAY: u64 = 24 * 60 * 60;

/// The audit in a folder. Every start of the service and every day begin a new file.
#[derive(Debug)]
pub struct Audit {
    /// The original folder. It names the place if the audit was moved.
    pub(crate) home: PathBuf,
    end: Mutex<End>,
    /// Held while files of the audit are moved or removed.
    pub(crate) moving: Mutex<()>,
}

/// The place where the next entry goes.
#[derive(Debug)]
pub(crate) struct End {
    pub(crate) folder: PathBuf,
    pub(crate) path: PathBuf,
    file: File,
    length: u64,
    /// When the file was begun, in days since 1970.
    day: u64,
    chain: Chain,
}

/// What the next line has to refer to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Chain {
    pub(crate) number: u64,
    pub(crate) previous: String,
}

impl Default for Chain {
    fn default() -> Self {
        Self {
            number: 1,
            previous: "none".to_owned(),
        }
    }
}

impl Audit {
    /// Continues the audit in this folder, or where it was moved to.
    ///
    /// # Errors
    ///
    /// Fails if the folder cannot be used. Damage does not prevent this, but it
    /// is reported by every reading from then on.
    pub fn open(home: &Path) -> Result<Self, Failure> {
        let what = "cannot open the audit";
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(home)
            .or_fail(ErrorCode::Unavailable, what)?;
        let folder = &current(home)?;
        if !folder.is_dir() {
            // Creating it would hide that a disk is missing, and all its entries.
            let text = format!("the logs lie in {}, is its disk missing?", folder.display());
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
        let (_, chain) = scan(&files(folder)?, beginning(home)?)?;
        save_room(folder);
        let (path, file) = begin(folder)?;
        Ok(Self {
            home: home.to_owned(),
            end: Mutex::new(End {
                folder: folder.clone(),
                path,
                file,
                length: 0,
                day: now() / DAY,
                chain,
            }),
            moving: Mutex::new(()),
        })
    }

    pub(crate) fn end(&self) -> MutexGuard<'_, End> {
        self.end.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves the audit to another folder. Entries can be added meanwhile. Says
    /// what could not be deleted at the earlier place.
    ///
    /// # Errors
    ///
    /// Fails if not everything arrives there. The audit then stays where it is.
    pub fn relocate(&self, to: &Path) -> Result<Option<String>, Failure> {
        let _moving = self.moving.lock().unwrap_or_else(PoisonError::into_inner);
        let from = self.end().folder.clone();
        let copy = Copy::begin(&from, to)?;
        // The new place is noted on the original disk, even if that one is full.
        use_room(&from);
        let mut end = self.end();
        let path = to.join(end.path.file_name().unwrap_or_default());
        let moved = copy.complete().and_then(|()| {
            let file = OpenOptions::new().write(true).open(&path);
            let file = file.or_fail(ErrorCode::Unavailable, "cannot open the copy")?;
            switch(&self.home, to).map(|()| file)
        });
        match moved {
            Ok(file) => {
                end.file = file;
                end.path = path;
                to.clone_into(&mut end.folder);
            }
            Err(failure) => {
                copy.give_up();
                return Err(failure);
            }
        }
        drop(end);
        let old = files(&from)?;
        let deleted = old.iter().try_for_each(fs::remove_file);
        Ok(deleted.err().map(|error| error.to_string()))
    }

    /// Tries to write to the disk of the audit.
    ///
    /// # Errors
    ///
    /// Fails if that is not possible.
    pub fn probe(&self) -> Result<(), Failure> {
        let path = self.end().folder.join("probe");
        let written = File::create(&path).and_then(|mut file| {
            file.write_all(&[1; 4096])?;
            file.sync_all()
        });
        let removed = fs::remove_file(&path);
        let result = written.and(removed);
        if result.is_ok() {
            save_room(&self.end().folder);
        }
        result.or_fail(ErrorCode::Unavailable, "cannot write the audit")
    }

    fn everything(&self) -> Result<Reading, Failure> {
        let end = self.end();
        scan(&files(&end.folder)?, beginning(&self.home)?).map(|(reading, _)| reading)
    }
}

impl Journal for Audit {
    fn record(&self, entry: Entry) -> Result<(), Failure> {
        let what = "cannot write the audit";
        let mut end = self.end();
        let day = now() / DAY;
        // Whole files become too old, not parts of them. If that fails, the present
        // one goes on.
        if end.day != day
            && end.length > 0
            && let Ok((path, file)) = begin(&end.folder)
        {
            (end.path, end.file) = (path, file);
            (end.length, end.day) = (0, day);
        }
        let line = Line {
            number: end.chain.number,
            time: now(),
            previous: end.chain.previous.clone(),
            entry,
        };
        let mut data = serde_json::to_vec(&line).or_fail(ErrorCode::Invalid, what)?;
        let previous = digest(&data).to_string();
        data.push(b'\n');
        let write = |end: &End| {
            let written = end.file.write_all_at(&data, end.length);
            written.and_then(|()| end.file.sync_data())
        };
        let mut written = write(&end);
        if written.is_err() && use_room(&end.folder) {
            written = write(&end);
        }
        if let Err(error) = written {
            // Removes half a line. The next entry goes to the same place.
            let _ = end.file.set_len(end.length);
            return Err(error).or_fail(ErrorCode::Unavailable, what);
        }
        end.length += data.len() as u64;
        end.chain = Chain {
            number: line.number + 1,
            previous,
        };
        Ok(())
    }

    fn search(&self, last: usize, find: &str) -> Result<Reading, Failure> {
        let mut reading = self.everything()?;
        let find = find.to_lowercase();
        if !find.is_empty() {
            reading.lines.retain(|line| line.entry.contains(&find));
        }
        let older = reading.lines.len().saturating_sub(last);
        reading.lines.drain(..older);
        // One fault can have many consequences. The first ones tell enough.
        reading.damage.truncate(20);
        Ok(reading)
    }

    fn order(&self, name: &str) -> Result<Vec<Line>, Failure> {
        let mut lines = self.everything()?.lines;
        lines.retain(|line| line.entry.order == name);
        Ok(lines)
    }

    fn unfinished(&self) -> Result<Vec<Entry>, Failure> {
        let mut open: Vec<Entry> = Vec::new();
        for Line { entry, .. } in self.everything()?.lines {
            open.retain(|other| other.order != entry.order);
            if entry.step == Step::Confirmed {
                open.push(entry);
            }
        }
        Ok(open)
    }
}

/// Creates the next file.
fn begin(folder: &Path) -> Result<(PathBuf, File), Failure> {
    let what = "cannot begin a file of the audit";
    let next = files(folder)?
        .last()
        .and_then(|path| path.file_stem()?.to_str()?.parse::<u64>().ok())
        .map_or(1, |last| last + 1);
    let path = folder.join(format!("{next:08}.jsonl"));
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .or_fail(ErrorCode::Unavailable, what)?;
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .or_fail(ErrorCode::Unavailable, what)?;
    Ok((path, file))
}

pub(crate) fn files(folder: &Path) -> Result<Vec<PathBuf>, Failure> {
    let what = "cannot read the audit";
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).or_fail(ErrorCode::Unavailable, what)? {
        let path = entry.or_fail(ErrorCode::Unavailable, what)?.path();
        if path.extension().is_some_and(|kind| kind == "jsonl") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Follows the chain through all files. After damage it goes on from the next
/// readable line, so that one fault does not hide everything after it.
fn scan(files: &[PathBuf], mut chain: Chain) -> Result<(Reading, Chain), Failure> {
    let first = chain.number;
    let mut reading = Reading {
        removed: first - 1,
        ..Reading::default()
    };
    for path in files {
        let data = fs::read(path).or_fail(ErrorCode::Unavailable, "cannot read the audit")?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let rows = data.split_inclusive(|&byte| byte == b'\n').enumerate();
        for (index, row) in rows {
            let place = format!("{name} line {}", index + 1);
            let line = row
                .strip_suffix(b"\n")
                .and_then(|row| Some((row, serde_json::from_slice::<Line>(row).ok()?)));
            let Some((row, line)) = line else {
                reading.damage.push(format!("{place} is not readable"));
                continue;
            };
            // Removing it was interrupted.
            if line.number < first {
                continue;
            }
            if line.number != chain.number || line.previous != chain.previous {
                let text = format!("{place} does not follow the entry before it");
                reading.damage.push(text);
            }
            chain = Chain {
                number: line.number + 1,
                previous: digest(row).to_string(),
            };
            reading.lines.push(line);
        }
    }
    reading.total = reading.lines.len();
    Ok((reading, chain))
}
