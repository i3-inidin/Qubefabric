//! Keeps the latest output and connections of a Cube without ever filling the
//! disk.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use qf_types::date;

use crate::cube::{create_private, older};
use crate::record::now;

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

    /// Continues the file: what a program said before it crashed is needed most
    /// after it was started again.
    pub(crate) fn resume(path: &Path) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        let file = options.create(true).append(true).mode(0o600).open(path)?;
        Ok(Self {
            path: path.to_owned(),
            size: file.metadata()?.len(),
            file,
            limit: FILE_LIMIT,
        })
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
            fs::rename(&self.path, older(&self.path))?;
            self.file = create_private(&self.path)?;
            self.size = 0;
        }
        self.file.write_all(data)?;
        self.size += count;
        Ok(())
    }
}

/// Copies the output of a run into the file until the writing side is closed.
pub(crate) fn keep(
    reader: impl Read,
    path: &Path,
    instance: &str,
    limit: Option<u64>,
) -> io::Result<()> {
    let mut log = Log::resume(path)?;
    log.limit = limit.unwrap_or(FILE_LIMIT);
    log.write(format!("--- {instance}, {} UTC ---\n", date(now())).as_bytes())?;
    copy(reader, log)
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
        let previous = older(&path);
        copy(&[b'x'; 50_000][..], Log::limited(&path, 10_000).unwrap()).unwrap();
        let size = |path: &Path| fs::metadata(path).unwrap().len();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(size(&path) <= 10_000 && size(&previous) <= 10_000);
        fs::remove_file(path).unwrap();
        fs::remove_file(previous).unwrap();
    }
}
