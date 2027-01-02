//! On which partition the data of a volume lies.

use std::fs::{self, DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;

use qf_service::DATA;
use qf_storage::{Purpose, expect, is_there, point, usual};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::statvfs;

use crate::disk::MIB;
use crate::store::{DATA_FILE, Spec, Volume, folder};

/// A volume never takes the last room of the disk of the server. Once that is
/// full, all Cubes stop.
const KEPT_MIB: u64 = 1024;
/// A partition with nothing but data can get nearly full.
const KEPT_ON_PARTITION_MIB: u64 = 16;
const WHAT: &str = "cannot look at the place of the volume";

impl Spec {
    /// The partition on which it is created. `None` stands for the disk of the
    /// server itself, which a manifest names with empty text.
    ///
    /// # Errors
    ///
    /// Fails if this is no name.
    pub fn place(&self, machine: bool) -> Result<Option<Id>, Failure> {
        match self.partition.as_deref() {
            Some("") => Ok(None),
            Some(name) => Id::parse(name)
                .or_fail(ErrorCode::Invalid, "name of a partition")
                .map(Some),
            None if machine => usual(Purpose::Machines),
            None => usual(Purpose::Cubes),
        }
    }
}

impl Volume {
    /// The partition with its data, if it is not on the disk of the server itself.
    #[must_use]
    pub const fn place(&self) -> Option<&Id> {
        self.note.place.as_ref()
    }

    /// The same volume on another place. Only for one that does not exist yet.
    #[must_use]
    pub fn at(mut self, place: Option<Id>) -> Self {
        self.note.place = place;
        self
    }

    /// The folder with the encrypted file.
    pub(crate) fn data_folder(&self) -> PathBuf {
        data_folder(self.place(), &self.cube, &self.name)
    }

    /// The encrypted file.
    pub(crate) fn file(&self) -> PathBuf {
        self.data_folder().join(DATA_FILE)
    }

    /// Creates the folder for the file.
    pub(crate) fn create_data_folder(&self) -> Result<(), Failure> {
        root(self.place())?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(self.data_folder())
            .or_fail(ErrorCode::Unavailable, "cannot create the volume")
    }

    /// Removes the file, wherever it is.
    pub(crate) fn discard_data(&self) {
        if let Some(place) = self.place() {
            let folder = self.data_folder();
            let _ = fs::remove_dir_all(&folder);
            // Only goes away with the last volume of the Cube there.
            let _ = folder.parent().map(fs::remove_dir);
            let _ = fs::remove_dir(point(place).join("volumes"));
        } else {
            let _ = fs::remove_file(self.file());
        }
    }

    /// Keeps others from opening or deleting it while its data is being moved.
    pub(crate) fn hold(&self) -> Result<File, Failure> {
        let what = "cannot lock the volume";
        let file = File::create(folder(&self.cube, &self.name).join(".moving"));
        let file = file.or_fail(ErrorCode::Unavailable, what)?;
        if file.try_lock().is_err() {
            let text = format!("volume {} is being moved", self.name);
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        Ok(file)
    }
}

pub(crate) fn data_folder(place: Option<&Id>, cube: &Id, name: &Id) -> PathBuf {
    match place {
        None => folder(cube, name),
        Some(place) => point(place)
            .join("volumes")
            .join(cube.as_str())
            .join(name.as_str()),
    }
}

/// A folder that shows how much room there is.
fn root(place: Option<&Id>) -> Result<PathBuf, Failure> {
    place.map_or_else(|| Ok(DATA.into()), expect)
}

/// Fails if this place does not have room for so much more.
///
/// # Errors
///
/// `Exhausted` with the reason, or `Unavailable` if the partition is not there.
pub fn expect_room(place: Option<&Id>, size_mib: u64) -> Result<(), Failure> {
    let folder = root(place)?;
    let disk = statvfs(&folder).or_fail(ErrorCode::Unavailable, WHAT)?;
    let (kept, why) = match place {
        Some(name) if !holds_logs(name) => (KEPT_ON_PARTITION_MIB, "there"),
        _ => (KEPT_MIB, "for the logs and the server itself"),
    };
    if disk.f_bavail * disk.f_frsize >= (size_mib + kept) * MIB {
        return Ok(());
    }
    let at = place.map_or_else(String::new, |name| format!(" on partition {name}"));
    let text = format!(
        "there is no room for a volume of {size_mib} MiB{at}. {kept} MiB must stay free {why}"
    );
    Err(Failure::new(ErrorCode::Exhausted, text))
}

fn holds_logs(name: &Id) -> bool {
    is_there(name) && point(name).join("logs").exists()
}
