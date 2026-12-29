//! Keeps the latest output and connections of a Cube without ever filling the
//! disk.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::cube::create_private;

/// Size of one file. At most two exist: the current and the previous one.
const FILE_LIMIT: u64 = 1024 * 1024;

/// A file that is replaced when it gets too large.
pub(crate) struct Log {
    path: PathBuf,
    file: File,
    size: u64,
    limit: u64,
}

impl Log {
    /// Begins a new file. An older one is lost.
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        Self::limited(path, FILE_LIMIT)
    }

    fn limited(path: &Path, limit: u64) -> io::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            file: create_private(path)?,
            size: 0,
            limit,
        })
    }

    /// Adds something.
    pub(crate) fn write(&mut self, data: &[u8]) -> io::Result<()> {
        let count = data.len() as u64;
        if self.size + count > self.limit {
            fs::rename(&self.path, self.path.with_extension("previous.log"))?;
            self.file = create_private(&self.path)?;
            self.size = 0;
        }
        self.file.write_all(data)?;
        self.size += count;
        Ok(())
    }
}

/// Copies the output into the file until the writing side is closed.
pub(crate) fn keep(reader: impl Read, path: &Path) -> io::Result<()> {
    copy(reader, Log::open(path)?)
}

fn copy(mut reader: impl Read, mut log: Log) -> io::Result<()> {
    let mut buffer = [0; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => log.write(&buffer[..count])?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn output_is_kept_but_limited() {
        let path = std::env::temp_dir().join(format!("qf-log-{}.log", std::process::id()));
        let previous = path.with_extension("previous.log");
        copy(&[b'x'; 50_000][..], Log::limited(&path, 10_000).unwrap()).unwrap();
        let size = |path: &Path| fs::metadata(path).unwrap().len();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(size(&path) <= 10_000 && size(&previous) <= 10_000);
        fs::remove_file(path).unwrap();
        fs::remove_file(previous).unwrap();
    }
}
