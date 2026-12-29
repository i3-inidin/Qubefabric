//! Where the audit lies, and how it moves to another place.
//!
//! A small file in the original folder names the place. It changes in a single
//! step after everything was copied and compared: before that, the earlier place
//! counts, and after it, the new one. There is never a mixture.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_service::{Service, store};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::store::files;

const POINTER: &str = "place";
/// Exists while a copy is not complete. Whatever lies next to it is worthless.
const DRAFT: &str = "incomplete";
const WHAT: &str = "cannot copy the audit";

/// The folder in which the audit of this server lies at the moment.
///
/// # Errors
///
/// Fails if that cannot be found out.
pub fn location() -> Result<PathBuf, Failure> {
    let missing = || Failure::new(ErrorCode::Invalid, "the audit has no folder");
    current(&Service::Audit.data().ok_or_else(missing)?)
}

pub(crate) fn current(home: &Path) -> Result<PathBuf, Failure> {
    match fs::read_to_string(home.join(POINTER)) {
        Ok(text) => Ok(PathBuf::from(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(home.to_owned()),
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, "cannot find the audit"),
    }
}

/// From now on the audit lies there. If it is uncertain whether this was
/// stored, what a restart would find decides.
pub(crate) fn switch(home: &Path, to: &Path) -> Result<(), Failure> {
    let what = "the path of the folder has unusual characters";
    let text = to
        .to_str()
        .ok_or_else(|| Failure::new(ErrorCode::Invalid, what))?;
    let stored = store(&home.join(POINTER), text.as_bytes());
    if stored.is_err() && current(home)? == to {
        return Ok(());
    }
    stored.or_fail(ErrorCode::Unavailable, "cannot note the new place")
}

/// A copy that is being made.
pub(crate) struct Copy {
    from: PathBuf,
    to: PathBuf,
}

impl Copy {
    /// Copies everything that is there already. More may be added meanwhile.
    pub(crate) fn begin(from: &Path, to: &Path) -> Result<Self, Failure> {
        let copy = Self {
            from: from.to_owned(),
            to: to.to_owned(),
        };
        let draft = to.join(DRAFT);
        if draft.exists() {
            copy.empty().or_fail(ErrorCode::Unavailable, WHAT)?;
        } else if !files(to)?.is_empty() {
            let text = format!("there is another audit in {}", to.display());
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        File::create(&draft)
            .and_then(|draft| draft.sync_all())
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        copy.add().or_fail(ErrorCode::Unavailable, WHAT)?;
        Ok(copy)
    }

    /// Copies what was added since. Nothing may be written any more.
    pub(crate) fn complete(&self) -> Result<(), Failure> {
        self.add().or_fail(ErrorCode::Unavailable, WHAT)?;
        for path in files(&self.from)? {
            let same = fs::read(&path).and_then(|data| {
                let copied = fs::read(self.target(&path))?;
                Ok(digest(&data) == digest(&copied))
            });
            if !same.or_fail(ErrorCode::Unavailable, WHAT)? {
                let text = "the copy of the audit differs from the original";
                return Err(Failure::new(ErrorCode::Unavailable, text));
            }
        }
        fs::remove_file(self.to.join(DRAFT))
            .and_then(|()| File::open(&self.to)?.sync_all())
            .or_fail(ErrorCode::Unavailable, WHAT)
    }

    /// Removes the copy. Failures leave files that the next attempt removes.
    pub(crate) fn give_up(&self) {
        let _ = File::create(self.to.join(DRAFT));
        if self.empty().is_ok() {
            let _ = fs::remove_file(self.to.join(DRAFT));
        }
    }

    fn target(&self, path: &Path) -> PathBuf {
        self.to.join(path.file_name().unwrap_or_default())
    }

    fn empty(&self) -> io::Result<()> {
        let found = files(&self.to).map_err(io::Error::other)?;
        found.iter().try_for_each(fs::remove_file)
    }

    fn add(&self) -> io::Result<()> {
        for path in files(&self.from).map_err(io::Error::other)? {
            let mut options = OpenOptions::new();
            options.create(true).append(true).mode(0o600);
            let mut copy = options.open(self.target(&path))?;
            let mut original = File::open(&path)?;
            original.seek(SeekFrom::Start(copy.metadata()?.len()))?;
            io::copy(&mut original.by_ref(), &mut copy)?;
            copy.sync_all()?;
        }
        Ok(())
    }
}
