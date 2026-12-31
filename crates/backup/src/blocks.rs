//! Parts of volumes. Each one is stored once, however many backups need it.

use std::collections::HashSet;
use std::fs::{self, DirBuilder, File};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_types::{Digest, ErrorCode, Failure, OrFail};
use rustix::fs::{SeekFrom, seek};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};

/// Large enough for short lists, small enough for little changes.
const BLOCK: u64 = 4 * 1024 * 1024;
const WRITE: &str = "cannot write the backup";
const READ: &str = "cannot read the backup";

/// Which blocks a file consists of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Map {
    /// Bytes of the whole file.
    size: u64,
    /// Checksums in the order of the file. Nothing stands for zeros only.
    blocks: Vec<Option<String>>,
}

impl Map {
    /// Bytes that are not only zeros, more or less.
    #[must_use]
    pub fn filled(&self) -> u64 {
        let blocks = self.blocks.iter().flatten().count();
        u64::try_from(blocks)
            .unwrap_or(u64::MAX)
            .saturating_mul(BLOCK)
            .min(self.size)
    }
}

/// The folder with all blocks.
#[derive(Debug)]
pub struct Blocks(PathBuf);

impl Blocks {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// Stores a file. `step` learns how many bytes were dealt with, and can end
    /// the work.
    ///
    /// # Errors
    ///
    /// Fails if a disk or `step` does.
    pub fn keep(
        &self,
        file: &File,
        step: &mut dyn FnMut(u64) -> Result<(), Failure>,
    ) -> Result<Map, Failure> {
        let what = "cannot read the volume";
        let size = file.metadata().or_fail(ErrorCode::Unavailable, what)?.len();
        let mut blocks = Vec::new();
        let mut data = Vec::new();
        for place in (0..size).step_by(4 * 1024 * 1024) {
            let length = BLOCK.min(size - place);
            if is_empty(file, place, length)? {
                blocks.push(None);
                continue;
            }
            data.resize(usize::try_from(length).unwrap_or_default(), 0);
            file.read_exact_at(&mut data, place)
                .or_fail(ErrorCode::Unavailable, what)?;
            blocks.push(if data.iter().all(|&byte| byte == 0) {
                None
            } else {
                Some(self.store(&data)?)
            });
            step(length)?;
        }
        Ok(Map { size, blocks })
    }

    fn store(&self, data: &[u8]) -> Result<String, Failure> {
        let name = digest(data).hex();
        let target = self.place(&name);
        let length = u64::try_from(data.len()).unwrap_or_default();
        if fs::metadata(&target).is_ok_and(|there| there.len() == length) {
            return Ok(name);
        }
        let draft = target.with_extension("draft");
        let written = target
            .parent()
            .map_or(Ok(()), |folder| {
                DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(folder)
            })
            .and_then(|()| {
                File::options()
                    .create(true)
                    .truncate(true)
                    .write(true)
                    .mode(0o600)
                    .open(&draft)
            })
            .and_then(|file| {
                file.write_all_at(data, 0)?;
                file.sync_data()?;
                fs::rename(&draft, &target)
            });
        written.or_fail(ErrorCode::Unavailable, WRITE)?;
        Ok(name)
    }

    /// Writes a file with this content. It must be new and full of zeros.
    ///
    /// # Errors
    ///
    /// Fails if a block is missing or damaged.
    pub fn bring(
        &self,
        map: &Map,
        file: &File,
        step: &mut dyn FnMut(u64) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        for (place, name) in (0..map.size).step_by(4 * 1024 * 1024).zip(&map.blocks) {
            let Some(name) = name else {
                continue;
            };
            let data = self.load(name)?;
            let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
            if length != BLOCK.min(map.size - place) {
                return Err(damaged(name));
            }
            file.write_all_at(&data, place)
                .or_fail(ErrorCode::Unavailable, "cannot write the volume")?;
            step(length)?;
        }
        Ok(())
    }

    fn load(&self, name: &str) -> Result<Vec<u8>, Failure> {
        // Comes from a file that others may have changed, so it is no path yet.
        let expected = Digest::parse(&format!("sha256:{name}")).map_err(|_| damaged(name))?;
        let file = File::open(self.place(&expected.hex())).or_fail(ErrorCode::Unavailable, READ)?;
        let mut data = Vec::new();
        file.take(BLOCK + 1)
            .read_to_end(&mut data)
            .or_fail(ErrorCode::Unavailable, READ)?;
        if digest(&data) != expected {
            return Err(damaged(name));
        }
        Ok(data)
    }

    /// Removes all blocks that none of these maps needs.
    ///
    /// # Errors
    ///
    /// Fails if the disk does.
    pub fn sweep(&self, needed: &[Map]) -> Result<(), Failure> {
        let what = "cannot remove old parts of the backup";
        let needed: HashSet<&str> = needed
            .iter()
            .flat_map(|map| map.blocks.iter().flatten().map(String::as_str))
            .collect();
        for folder in entries(&self.0).or_fail(ErrorCode::Unavailable, what)? {
            for file in entries(&folder).or_fail(ErrorCode::Unavailable, what)? {
                let name = file.file_name().and_then(|name| name.to_str());
                if !name.is_some_and(|name| needed.contains(name)) {
                    fs::remove_file(&file).or_fail(ErrorCode::Unavailable, what)?;
                }
            }
        }
        Ok(())
    }

    /// Not too many files in one folder.
    fn place(&self, name: &str) -> PathBuf {
        self.0.join(&name[..2]).join(name)
    }
}

/// Whether the file system knows that nothing was ever written here.
fn is_empty(file: &File, place: u64, length: u64) -> Result<bool, Failure> {
    match seek(file, SeekFrom::Data(place)) {
        Ok(next) => Ok(next >= place + length),
        // There is nothing up to the end.
        Err(Errno::NXIO) => Ok(true),
        // It does not tell, so somebody has to look.
        Err(Errno::INVAL | Errno::OPNOTSUPP) => Ok(false),
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, "cannot read the volume"),
    }
}

fn entries(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?.map(|entry| Ok(entry?.path())).collect(),
    }
}

fn damaged(name: &str) -> Failure {
    let text = format!("a part of the backup is damaged: {}", qf_types::quoted(name));
    Failure::new(ErrorCode::Denied, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("qf-blocks-{name}-{id}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn file(path: &Path) -> File {
        let mut options = File::options();
        options.create(true).truncate(true).read(true).write(true);
        options.open(path).unwrap()
    }

    #[test]
    fn a_file_comes_back_and_only_changes_take_room() {
        let folder = folder("back");
        let blocks = Blocks::new(folder.join("blocks"));
        let count = || -> usize {
            let folders = entries(&blocks.0).unwrap();
            folders.iter().map(|one| entries(one).unwrap().len()).sum()
        };
        let original = file(&folder.join("original"));
        original.set_len(3 * BLOCK + 5).unwrap();
        original.write_all_at(b"begin", 0).unwrap();
        original.write_all_at(b"end", 3 * BLOCK + 2).unwrap();
        let first = blocks.keep(&original, &mut |_| Ok(())).unwrap();
        assert_eq!(count(), 2);
        assert_eq!(first.filled(), 2 * BLOCK);

        original.write_all_at(b"BEGIN", 0).unwrap();
        let second = blocks.keep(&original, &mut |_| Ok(())).unwrap();
        assert_eq!(count(), 3);

        for (map, begin) in [(&first, b"begin"), (&second, b"BEGIN")] {
            let copy = file(&folder.join("copy"));
            copy.set_len(3 * BLOCK + 5).unwrap();
            blocks.bring(map, &copy, &mut |_| Ok(())).unwrap();
            let data = fs::read(folder.join("copy")).unwrap();
            assert_eq!(&data[..5], begin);
            assert!(data.ends_with(b"end"));
        }

        blocks.sweep(std::slice::from_ref(&second)).unwrap();
        assert_eq!(count(), 2);
        let copy = file(&folder.join("copy"));
        assert!(blocks.bring(&first, &copy, &mut |_| Ok(())).is_err());
        assert!(blocks.bring(&second, &copy, &mut |_| Ok(())).is_ok());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_part_is_noticed() {
        let folder = folder("damaged");
        let blocks = Blocks::new(folder.join("blocks"));
        let original = file(&folder.join("original"));
        original.write_all_at(b"something", 0).unwrap();
        let mut map = blocks.keep(&original, &mut |_| Ok(())).unwrap();
        let name = map.blocks[0].clone().unwrap();
        fs::write(blocks.place(&name), b"sOmething").unwrap();
        let copy = file(&folder.join("copy"));
        let failure = blocks.bring(&map, &copy, &mut |_| Ok(())).unwrap_err();
        assert!(failure.to_string().contains("damaged"));
        map.blocks[0] = Some("../../etc/passwd".to_owned());
        assert!(blocks.bring(&map, &copy, &mut |_| Ok(())).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
