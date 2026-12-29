//! Folders that belong to Qubefabric, and how that is proven.
//!
//! A folder with the right name alone proves nothing: somebody else may have
//! created it. Whoever creates a folder here puts a mark into it. Without the
//! mark, a folder is neither used nor removed.

use std::fs::{self, DirBuilder, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use qf_types::{ErrorCode, Failure, OrFail};

const MARK: &str = "belongs-to-qubefabric";

/// Creates a folder with its mark, or recognizes the own one.
///
/// # Errors
///
/// `Conflict` if there is something else in its place. It stays untouched.
pub fn claim(folder: &Path) -> Result<(), Failure> {
    let what = format!("cannot create {}", folder.display());
    match DirBuilder::new().mode(0o700).create(folder) {
        Ok(()) => {
            let marked = File::create_new(folder.join(MARK)).and_then(|mark| mark.sync_all());
            if marked.is_err() {
                // Without the mark, nobody would recognize the folder later.
                let _ = fs::remove_file(folder.join(MARK));
                let _ = fs::remove_dir(folder);
            }
            marked.or_fail(ErrorCode::Unavailable, &what)
        }
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            Err(error).or_fail(ErrorCode::Unavailable, &what)
        }
        Err(_) if is_own(folder) => Ok(()),
        Err(_) => {
            let text = format!("{} does not belong to Qubefabric", folder.display());
            Err(Failure::new(ErrorCode::Conflict, text))
        }
    }
}

/// Whether this is a folder with the mark. A link never counts.
#[must_use]
pub fn is_own(folder: &Path) -> bool {
    let real = |path: &Path| path.symlink_metadata().ok();
    real(folder).is_some_and(|data| data.is_dir())
        && real(&folder.join(MARK)).is_some_and(|data| data.is_file())
}

/// Removes a folder with everything in it. The mark goes last, so that an
/// interrupted removal can be continued.
///
/// # Errors
///
/// Fails if the folder has no mark or something cannot be removed.
pub fn discard(folder: &Path) -> io::Result<()> {
    if !is_own(folder) {
        return Err(io::Error::other("the folder does not belong to Qubefabric"));
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name() == MARK {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    fs::remove_file(folder.join(MARK))?;
    fs::remove_dir(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_marked_folders_are_used_and_removed() {
        let name = format!("qf-service-own-{}", std::process::id());
        let base = std::env::temp_dir().join(name);
        fs::create_dir(&base).unwrap();
        let foreign = base.join("foreign");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("file"), "not ours").unwrap();
        assert_eq!(claim(&foreign).unwrap_err().code(), ErrorCode::Conflict);
        assert!(discard(&foreign).is_err());
        assert!(foreign.join("file").exists());

        let own = base.join("own");
        claim(&own).unwrap();
        claim(&own).unwrap();
        fs::create_dir(own.join("folder")).unwrap();
        fs::write(own.join("folder/file"), "ours").unwrap();
        discard(&own).unwrap();
        assert!(!own.exists());

        // A link to an own folder is not the folder itself.
        claim(&own).unwrap();
        std::os::unix::fs::symlink(&own, base.join("link")).unwrap();
        assert!(discard(&base.join("link")).is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
