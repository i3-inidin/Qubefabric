//! Settings that the server writes for the program of a Cube.
//!
//! Only the Cube that receives the visitors of websites has some: which names
//! there are, which certificates belong to them and where the pages come from.
//! They lie in memory, and its program cannot change them.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};

use qf_service::RUN;
use qf_types::{ErrorCode, Failure, Id, OrFail};

/// Where the program finds them.
pub(crate) const PLACE: &str = "/etc/envoy";
const WHAT: &str = "cannot write the settings of the Cube";

/// Replaces settings, given as names of files and what they contain. A running
/// program notices that.
///
/// # Errors
///
/// Fails if they cannot be written. Each file is either complete or as before.
pub fn write_settings(cube: &Id, files: &[(&str, Vec<u8>)]) -> Result<(), Failure> {
    let folder = folder(cube);
    let write = || {
        let created = DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(&folder);
        created?;
        fs::set_permissions(&folder, Permissions::from_mode(0o750))?;
        let group = folder.metadata()?.gid();
        for (name, data) in files {
            let (path, new) = (folder.join(name), folder.join(format!(".{name}")));
            File::create(&new)?.write_all(data)?;
            hand_over(&new, group)?;
            // Programs watch for exactly this.
            fs::rename(&new, &path)?;
        }
        Ok::<_, io::Error>(())
    };
    write().or_fail(ErrorCode::Unavailable, WHAT)
}

/// The folder with the settings of this Cube, if it has some, readable for the
/// group with this number.
pub(crate) fn settings(cube: &Id, group: u32) -> Result<Option<PathBuf>, Failure> {
    let folder = folder(cube);
    if !folder.is_dir() {
        return Ok(None);
    }
    let prepare = || {
        for entry in folder.read_dir()? {
            hand_over(&entry?.path(), group)?;
        }
        chown(&folder, Some(0), Some(group))
    };
    prepare().or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(Some(folder))
}

/// Lets the group with this number read a file, and nobody change it.
pub(crate) fn hand_over(file: &Path, group: u32) -> io::Result<()> {
    chown(file, Some(0), Some(group))?;
    fs::set_permissions(file, Permissions::from_mode(0o440))
}

fn folder(cube: &Id) -> PathBuf {
    Path::new(RUN).join("settings").join(cube.as_str())
}
