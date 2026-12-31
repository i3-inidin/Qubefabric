//! What a backup needs: a file that stands still, and the way back.
//!
//! A backup copies the encrypted file as it is. So it needs no key, and whoever
//! finds the copy can read nothing without the KMS.

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use qf_service::{DATA, RUN};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::{FallocateFlags, fallocate, statvfs};

use crate::disk::{KEPT_MIB, MIB};
use crate::store::{Keys, Volume, create_folder, folder};
use crate::tools::{Tool, run};

/// Volumes whose content does not change until this is dropped. Programs that
/// write wait for that long. They do not notice anything else.
#[derive(Debug)]
pub struct Still(Vec<Volume>);

impl Still {
    /// Lets the open ones of these volumes stand still.
    ///
    /// # Errors
    ///
    /// Fails if one of them does not. None stands still then.
    pub fn new(volumes: &[Volume]) -> Result<Self, Failure> {
        let mut still = Self(Vec::new());
        for volume in volumes.iter().filter(|volume| volume.is_open()) {
            let what = "cannot let the volume stand still";
            let mark = mark(volume);
            // First the note: whoever finds it lets the volume go on.
            fs::create_dir_all(marks())
                .and_then(|()| fs::write(&mark, ""))
                .or_fail(ErrorCode::Unavailable, what)?;
            still.0.push(volume.clone());
            let mut freeze = Tool::Freeze.command()?;
            run(freeze.arg("--freeze").arg(volume.mount_point()), &[])?;
        }
        Ok(still)
    }

    /// Lets all of them go on. Returns whether they stood still until now: a
    /// Cube that ends in between does not wait.
    #[must_use]
    pub fn end(self) -> bool {
        self.0.iter().all(|volume| mark(volume).exists())
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        for volume in &self.0 {
            let _ = go_on(volume);
        }
    }
}

/// Lets a volume go on that stands still.
pub(crate) fn go_on(volume: &Volume) -> Result<(), Failure> {
    let mark = mark(volume);
    if !mark.exists() {
        return Ok(());
    }
    let mut thaw = Tool::Freeze.command()?;
    let result = run(thaw.arg("--unfreeze").arg(volume.mount_point()), &[]);
    // It also fails if the volume did not stand still yet. Trying again would
    // not change anything.
    let _ = fs::remove_file(mark);
    result
}

/// Lets all volumes go on. For the case that a backup was interrupted.
///
/// # Errors
///
/// Fails if the volumes cannot be listed.
pub fn all_go_on() -> Result<(), Failure> {
    if marks().exists() {
        for volume in Volume::all()? {
            let _ = go_on(&volume);
        }
    }
    Ok(())
}

fn marks() -> PathBuf {
    Path::new(RUN).join("volumes-still")
}

fn mark(volume: &Volume) -> PathBuf {
    marks().join(&volume.note.id)
}

impl Volume {
    /// The encrypted file, for reading.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be opened.
    pub fn data(&self) -> Result<File, Failure> {
        File::open(self.file()).or_fail(ErrorCode::Unavailable, "cannot read the volume")
    }

    /// Everything that has to be kept together with the file. It contains the key
    /// in wrapped form only.
    ///
    /// # Errors
    ///
    /// Never in practice.
    pub fn about(&self) -> Result<String, Failure> {
        serde_json::to_string(&self.note).or_fail(ErrorCode::Invalid, "volume")
    }

    /// Reads what [`Volume::about`] has returned.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be understood.
    pub fn from_about(cube: Id, name: Id, about: &str) -> Result<Self, Failure> {
        let note = serde_json::from_str(about);
        let note = note.or_fail(ErrorCode::Invalid, "volume in the backup")?;
        Ok(Self { cube, name, note })
    }

    /// Fails if this server does not get the key.
    ///
    /// # Errors
    ///
    /// See [`Keys::open`].
    pub fn check_key(&self, keys: &dyn Keys) -> Result<(), Failure> {
        keys.open(self.key(), &self.purpose()).map(|_| ())
    }
}

/// Puts a volume in place whose file comes from elsewhere. One of the same name
/// is replaced once the new one is complete. `fill` writes the file.
///
/// # Errors
///
/// Fails if there is no room for both, if the KMS does not give the key, or if
/// the key does not fit. Then everything is as before.
pub fn bring_back(
    volume: &Volume,
    keys: &dyn Keys,
    fill: impl FnOnce(&File) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let what = "cannot bring the volume back";
    let present = Volume::find(&volume.cube, &volume.name)?;
    if present.is_some_and(|present| present.is_open()) {
        let text = format!("volume {} is in use", volume.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let key = keys.open(volume.key(), &volume.purpose())?;
    create_folder(&volume.cube, &volume.name)?;
    let draft = folder(&volume.cube, &volume.name).join("draft.luks");
    let _ = fs::remove_file(&draft);
    let size = volume.size_mib();
    let disk = statvfs(DATA).or_fail(ErrorCode::Unavailable, what)?;
    if disk.f_bavail * disk.f_frsize < (size + KEPT_MIB) * MIB {
        let text = format!(
            "there is no room for volume {} with {size} MiB. If the present one is not needed \
             any more, delete it first",
            volume.name
        );
        return Err(Failure::new(ErrorCode::Exhausted, text));
    }
    let written = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&draft)
        .or_fail(ErrorCode::Unavailable, what)
        .and_then(|file| {
            fallocate(&file, FallocateFlags::empty(), 0, size * MIB)
                .or_fail(ErrorCode::Exhausted, what)?;
            fill(&file)?;
            file.sync_all().or_fail(ErrorCode::Unavailable, what)
        })
        .and_then(|()| {
            let mut test = Tool::Cryptsetup.command()?;
            test.args(["open", "--type", "luks2", "--test-passphrase"]);
            run(test.args(["--key-file", "-"]).arg(&draft), &key)
        })
        .and_then(|()| {
            fs::rename(&draft, volume.file()).or_fail(ErrorCode::Unavailable, what)?;
            volume.save()
        });
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written
}
