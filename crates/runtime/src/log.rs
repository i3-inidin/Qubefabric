//! Keeps the latest output of a Cube without ever filling the disk.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use crate::cube::create_private;

/// Size of one file. At most two exist: the current and the previous one.
const FILE_LIMIT: u64 = 1024 * 1024;

/// Copies the output into the file until the writing side is closed.
pub(crate) fn keep(reader: impl Read, path: &Path) -> io::Result<()> {
    keep_limited(reader, path, FILE_LIMIT)
}

fn keep_limited(mut reader: impl Read, path: &Path, limit: u64) -> io::Result<()> {
    let mut file = create_private(path)?;
    let mut size = 0;
    let mut buffer = [0; 8192];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if size + count as u64 > limit {
            fs::rename(path, path.with_extension("previous.log"))?;
            file = create_private(path)?;
            size = 0;
        }
        file.write_all(&buffer[..count])?;
        size += count as u64;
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
        keep_limited(&[b'x'; 50_000][..], &path, 10_000).unwrap();
        let size = |path: &Path| fs::metadata(path).unwrap().len();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(size(&path) <= 10_000 && size(&previous) <= 10_000);
        fs::remove_file(path).unwrap();
        fs::remove_file(previous).unwrap();
    }
}
