//! Builds the file system of a Cube from the layers of its image.
//!
//! Layers come from outside. A path in them must never reach a file of the
//! server, neither through `..` nor through a symbolic link. Device files and
//! the special rights to become another user are not taken over.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, lchown, symlink};
use std::path::{Component, Path, PathBuf};

use qf_supply::{Image, LayerReader};
use qf_types::{ErrorCode, Failure, OrFail};
use tar::{Archive, Entry, EntryType};

/// Number of user numbers each Cube has for itself.
pub(crate) const USERS: u32 = 65_536;
/// Most files one image may contain.
const ENTRY_LIMIT: usize = 1_000_000;

/// Unpacks all layers into the new, empty folder `root`. Files belong to user
/// numbers starting at `first_user`, which exist for this Cube only.
pub(crate) fn unpack(image: &Image, root: &Path, first_user: u32) -> Result<(), Failure> {
    let root = root
        .canonicalize()
        .or_fail(ErrorCode::Unavailable, "cannot open Cube folder")?;
    let mut target = Target {
        root,
        first_user,
        entries: 0,
    };
    for layer in image.layers() {
        target
            .add(layer?)
            .or_fail(ErrorCode::Denied, "cannot unpack image")?;
    }
    Ok(())
}

struct Target {
    root: PathBuf,
    first_user: u32,
    entries: usize,
}

impl Target {
    fn add(&mut self, layer: LayerReader) -> io::Result<()> {
        let mut archive = Archive::new(layer);
        // Paths written by this layer. An "opaque" mark hides only older ones.
        let mut written = HashSet::new();
        for entry in archive.entries()? {
            self.entries += 1;
            if self.entries > ENTRY_LIMIT {
                return Err(io::Error::other("image contains too many files"));
            }
            self.add_entry(entry?, &mut written)?;
        }
        // Only now is it proven that this layer was the named one.
        archive.into_inner().finish()
    }

    fn add_entry(
        &self,
        mut entry: Entry<'_, LayerReader>,
        written: &mut HashSet<PathBuf>,
    ) -> io::Result<()> {
        let kind = entry.header().entry_type();
        if kind == EntryType::XGlobalHeader {
            return Ok(());
        }
        let relative = clean(&entry.path()?)?;
        let Some(name) = relative.file_name().map(OsStr::to_owned) else {
            return self.finish(&entry, &self.root.clone()); // the root itself
        };
        let parent = self.folder(relative.parent().unwrap_or(Path::new("")))?;

        if name.as_bytes() == b".wh..wh..opq" {
            return hide_older(&parent, written);
        }
        if let Some(hidden) = name.as_bytes().strip_prefix(b".wh.") {
            if matches!(hidden, b"" | b"." | b"..") {
                return Err(io::Error::other("image contains a damaged removal mark"));
            }
            return remove(&parent.join(OsStr::from_bytes(hidden)));
        }

        let path = parent.join(name);
        let is_folder = |path: &Path| path.symlink_metadata().is_ok_and(|data| data.is_dir());
        if !(kind == EntryType::Directory && is_folder(&path)) {
            remove(&path)?;
        }
        match kind {
            EntryType::Directory => {
                if !is_folder(&path) {
                    fs::create_dir(&path)?;
                }
                self.finish(&entry, &path)?;
            }
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => {
                let mut file = File::create_new(&path)?;
                io::copy(&mut entry, &mut file)?;
                self.finish(&entry, &path)?;
            }
            EntryType::Symlink => {
                symlink(link_target(&entry)?, &path)?;
                self.own(&entry, &path)?;
            }
            EntryType::Link => fs::hard_link(self.file(&link_target(&entry)?)?, &path)?,
            other => {
                let text = format!("image contains a special file of type {other:?}");
                return Err(io::Error::other(text));
            }
        }
        written.insert(path);
        Ok(())
    }

    fn folder(&self, relative: &Path) -> io::Result<PathBuf> {
        folder(&self.root, relative, self.first_user)
    }

    /// Finds an existing regular file inside the root, for a hard link.
    fn file(&self, target: &Path) -> io::Result<PathBuf> {
        let relative = clean(target)?;
        let name = relative
            .file_name()
            .ok_or_else(|| io::Error::other("image contains an empty link"))?;
        let path = self
            .folder(relative.parent().unwrap_or(Path::new("")))?
            .join(name);
        let data = path.symlink_metadata()?;
        if data.is_file() || data.is_symlink() {
            return Ok(path);
        }
        Err(io::Error::other("image links to something that is no file"))
    }

    /// Sets owner and permissions, without the bits for changing the user.
    fn finish(&self, entry: &Entry<'_, LayerReader>, path: &Path) -> io::Result<()> {
        self.own(entry, path)?;
        let mode = entry.header().mode()? & 0o1777;
        fs::set_permissions(path, Permissions::from_mode(mode))
    }

    fn own(&self, entry: &Entry<'_, LayerReader>, path: &Path) -> io::Result<()> {
        let user = self.shift(entry.header().uid()?)?;
        let group = self.shift(entry.header().gid()?)?;
        lchown(path, Some(user), Some(group))
    }

    fn shift(&self, number: u64) -> io::Result<u32> {
        u32::try_from(number)
            .ok()
            .filter(|number| *number < USERS)
            .and_then(|number| self.first_user.checked_add(number))
            .ok_or_else(|| io::Error::other("image uses a user number above 65535"))
    }
}

/// Finds a folder inside the root and creates missing parts.
pub(crate) fn folder(root: &Path, relative: &Path, first_user: u32) -> io::Result<PathBuf> {
    let mut current = root.to_owned();
    for part in relative.components() {
        let next = current.join(part);
        if next.symlink_metadata().is_err() {
            fs::create_dir(&next)?;
            lchown(&next, Some(first_user), Some(first_user))?;
            fs::set_permissions(&next, Permissions::from_mode(0o755))?;
        }
        // Follows links, then insists on still being inside.
        current = next.canonicalize()?;
        if !current.starts_with(root) || !current.is_dir() {
            return Err(io::Error::other("image path leaves the Cube folder"));
        }
    }
    Ok(current)
}

/// Reduces a path to its plain names. `..` is refused, not resolved.
pub(crate) fn clean(path: &Path) -> io::Result<PathBuf> {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => result.push(name),
            Component::CurDir | Component::RootDir => {}
            Component::ParentDir | Component::Prefix(_) => {
                return Err(io::Error::other("image contains a path with .."));
            }
        }
    }
    Ok(result)
}

fn link_target(entry: &Entry<'_, LayerReader>) -> io::Result<PathBuf> {
    entry
        .link_name()?
        .map(std::borrow::Cow::into_owned)
        .ok_or_else(|| io::Error::other("image contains a link without a target"))
}

/// Removes what older layers put into this folder.
fn hide_older(folder: &Path, written: &HashSet<PathBuf>) -> io::Result<()> {
    for child in fs::read_dir(folder)? {
        let path = child?.path();
        if !written.iter().any(|kept| kept.starts_with(&path)) {
            remove(&path)?;
        }
    }
    Ok(())
}

/// Removes a file, link or folder. Links are removed, not followed.
fn remove(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(data) if data.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_paths_are_kept_and_parent_paths_refused() {
        assert_eq!(
            clean(Path::new("./etc/passwd")).unwrap(),
            Path::new("etc/passwd")
        );
        assert_eq!(clean(Path::new("/etc")).unwrap(), Path::new("etc"));
        assert!(clean(Path::new("a/../../etc")).is_err());
    }

    #[test]
    fn a_link_out_of_the_root_is_noticed() {
        let base = std::env::temp_dir().join(format!("qf-unpack-{}", std::process::id()));
        let root = base.join("root");
        fs::create_dir_all(&root).unwrap();
        symlink("/etc", root.join("out")).unwrap();
        let target = Target {
            root: root.canonicalize().unwrap(),
            first_user: 0,
            entries: 0,
        };
        assert!(target.folder(Path::new("out")).is_err());
        assert!(target.file(Path::new("out/passwd")).is_err());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn user_numbers_stay_inside_the_range_of_the_cube() {
        let target = Target {
            root: PathBuf::new(),
            first_user: 1_000_000,
            entries: 0,
        };
        assert_eq!(target.shift(101).unwrap(), 1_000_101);
        assert!(target.shift(65_536).is_err());
        assert!(target.shift(u64::MAX).is_err());
    }
}
