//! Creates, opens and closes the encrypted file of a volume.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use openssl::rand::rand_bytes;
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::{FallocateFlags, fallocate, statvfs};

use crate::copy::go_on;
use crate::grow::{extend, fill_up};
use crate::owner::move_along;
use crate::store::{Keys, Spec, Volume, create_folder, folder, mounts, use_keys};
use crate::tools::{Tool, run};

/// Two keys of 256 bits each, as AES-256-XTS needs them.
const KEY_BYTES: usize = 64;
pub(crate) const MIB: u64 = 1024 * 1024;
/// A volume never takes the last room of the disk. On a server that has run out
/// of it, all Cubes stop.
pub(crate) const KEPT_MIB: u64 = 1024;
/// The part of the file system that the Cube gets to see. Next to it lies
/// `lost+found`, which some databases do not tolerate in their folder.
const CONTENT: &str = "content";

/// An open volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// Folder on the server with the content.
    pub source: PathBuf,
    /// Where the Cube finds it.
    pub path: String,
}

impl Opened {
    /// Gives a new, empty volume to the user of the program. Later on, the Cube
    /// decides about its files itself. They only move along if its user numbers
    /// begin with another one than before.
    ///
    /// # Errors
    ///
    /// Fails if the disk does.
    pub fn hand_over(&self, first_user: u32, user: u32, group: u32) -> Result<(), Failure> {
        let what = "cannot hand over the volume";
        let data = self.source.symlink_metadata();
        if data.or_fail(ErrorCode::Unavailable, what)?.uid() != 0 {
            let moved = move_along(&self.source, first_user);
            return moved.or_fail(ErrorCode::Unavailable, what);
        }
        fs::set_permissions(&self.source, Permissions::from_mode(0o750))
            .and_then(|()| {
                chown(
                    &self.source,
                    Some(first_user + user),
                    Some(first_user + group),
                )
            })
            .or_fail(ErrorCode::Unavailable, what)
    }
}

impl Volume {
    /// The content, if the volume is open, to be found at `path` by somebody else
    /// than its own Cube.
    #[must_use]
    pub fn opened(&self, path: &str) -> Option<Opened> {
        let source = self.mount_point().join(CONTENT);
        source.is_dir().then(|| Opened {
            source,
            path: path.to_owned(),
        })
    }
}

/// Opens all volumes of a Cube. Missing ones are created, and those that are
/// wanted larger grow. Either all of them are open on return or none.
///
/// # Errors
///
/// Fails if the KMS does not cooperate, or if the disk is full.
pub fn open_all(cube: &Id, specs: &[Spec], keys: &dyn Keys) -> Result<Vec<Opened>, Failure> {
    let result: Result<Vec<_>, _> = specs.iter().map(|spec| open(cube, spec, keys)).collect();
    if result.is_err() {
        close_all(cube)?;
    }
    result
}

fn open(cube: &Id, spec: &Spec, keys: &dyn Keys) -> Result<Opened, Failure> {
    let name = Id::parse(&spec.name).or_fail(ErrorCode::Invalid, "volume name")?;
    let mut volume = match Volume::find(cube, &name)? {
        Some(volume) => {
            let key = keys.open(volume.key(), &volume.purpose())?;
            if spec.size_mib > volume.size_mib() {
                close(&volume)?;
                extend(&volume, spec.size_mib)?;
            }
            unlock(&volume, &key)?;
            volume
        }
        None => create(cube, &name, spec.size_mib, keys)?,
    };
    let source = mount(&volume)?;
    if spec.size_mib > volume.size_mib() {
        fill_up(&mut volume, spec.size_mib)?;
    }
    Ok(Opened {
        source,
        path: spec.path.clone(),
    })
}

/// Fails if the disk does not have room for so much more.
///
/// # Errors
///
/// `Exhausted` with the reason.
pub fn expect_room(size_mib: u64) -> Result<(), Failure> {
    let what = "cannot look at the disk of the server";
    let disk = statvfs(DATA).or_fail(ErrorCode::Unavailable, what)?;
    if disk.f_bavail * disk.f_frsize >= (size_mib + KEPT_MIB) * MIB {
        return Ok(());
    }
    let text = format!(
        "there is no room for a volume of {size_mib} MiB. {KEPT_MIB} MiB must stay free \
         for the logs and the server itself"
    );
    Err(Failure::new(ErrorCode::Exhausted, text))
}

/// Creates a volume. Its note is written last: without one, whatever is there
/// is the rest of an earlier attempt and holds no data of anybody.
fn create(cube: &Id, name: &Id, size_mib: u64, keys: &dyn Keys) -> Result<Volume, Failure> {
    let what = "cannot create the volume";
    let mut key = [0; KEY_BYTES];
    rand_bytes(&mut key).or_fail(ErrorCode::Unavailable, "no random numbers")?;
    let _same = use_keys()?;
    // First of all: without the KMS, not even a file is created.
    let volume = Volume::with_key(cube, name, size_mib, &key, keys)?;

    let place = folder(cube, name);
    if place.exists() {
        // Before measuring: it takes the very room that is needed.
        fs::remove_dir_all(&place).or_fail(ErrorCode::Unavailable, what)?;
    }
    expect_room(size_mib)?;
    create_folder(cube, name)?;
    let made = fill(&volume, &key).and_then(|()| volume.save());
    if let Err(failure) = made {
        close(&volume)?;
        // What stays in spite of this is removed by the next attempt.
        let _ = fs::remove_dir_all(&place);
        return Err(failure);
    }
    Ok(volume)
}

/// Makes the encrypted file and an empty file system in it. It is open on return.
fn fill(volume: &Volume, key: &[u8]) -> Result<(), Failure> {
    let size_mib = volume.size_mib();
    let file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(volume.file())
        .or_fail(ErrorCode::Unavailable, "cannot create the volume")?;
    // Takes the whole space now. A database must not find out later that the
    // disk was promised to several of them.
    fallocate(&file, FallocateFlags::empty(), 0, size_mib * MIB).or_fail(
        ErrorCode::Exhausted,
        &format!("there is no room for a volume of {size_mib} MiB"),
    )?;
    let path = volume.file();
    let mut format = Tool::Cryptsetup.command()?;
    format.args(["luksFormat", "--batch-mode", "--type", "luks2"]);
    format.args(["--cipher", "aes-xts-plain64", "--key-size", "512"]);
    // The key is random already. Making guesses slow would only cost time.
    format.args(["--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000"]);
    run(format.args(["--key-file", "-"]).arg(&path), key)?;
    unlock(volume, key)?;
    let mut filesystem = Tool::Filesystem.command()?;
    filesystem.args(["-q", "-m", "0", "-E", "nodiscard"]);
    run(filesystem.arg(volume.device()), &[])
}

fn unlock(volume: &Volume, key: &[u8]) -> Result<(), Failure> {
    // Left over from a run whose end nobody saw. It is certainly over.
    close(volume)?;
    let mut open = Tool::Cryptsetup.command()?;
    open.args(["open", "--type", "luks2", "--key-file", "-"]);
    open.arg(volume.file()).arg(volume.mapping());
    run(&mut open, key)
}

fn mount(volume: &Volume) -> Result<PathBuf, Failure> {
    let what = "cannot open the volume";
    let point = volume.mount_point();
    let content = point.join(CONTENT);
    let folder = |path: &Path| DirBuilder::new().recursive(true).mode(0o711).create(path);
    folder(&mounts())
        .and_then(|()| folder(&point))
        .or_fail(ErrorCode::Unavailable, what)?;
    let mut mount = Tool::Mount.command()?;
    // Programs come from the signed image only, never from data.
    mount.args(["-t", "ext4", "-o", "nosuid,nodev,noexec"]);
    let mounted = run(mount.arg(volume.device()).arg(&point), &[]).and_then(|()| {
        if content.is_dir() {
            return Ok(());
        }
        folder(&content).or_fail(ErrorCode::Unavailable, what)
    });
    if mounted.is_err() {
        close(volume)?;
    }
    mounted.map(|()| content)
}

/// Closes all volumes of a Cube whose run is certainly over.
///
/// # Errors
///
/// `UnknownOutcome` if one of them is still open afterwards.
pub fn close_all(cube: &Id) -> Result<(), Failure> {
    Volume::of(cube)?.iter().try_for_each(close)
}

/// Closes a volume. Succeeds if it is not open.
///
/// # Errors
///
/// `UnknownOutcome` if it is still open afterwards.
pub fn close(volume: &Volume) -> Result<(), Failure> {
    let point = volume.mount_point();
    // A backup never holds up the end of a Cube. It notices and begins anew.
    let _ = go_on(volume);
    let mut last = Ok(());
    // The kernel needs a moment to let go of a file system.
    for _ in 0..50 {
        if is_mounted(&point)? {
            last = run(Tool::Unmount.command()?.arg(&point), &[]);
        } else if volume.is_open() {
            let mut close = Tool::Cryptsetup.command()?;
            last = run(close.arg("close").arg(volume.mapping()), &[]);
        } else {
            return match fs::remove_dir(&point) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    Err(error).or_fail(ErrorCode::Unavailable, "cannot close the volume")
                }
                _ => Ok(()),
            };
        }
        if last.is_err() {
            sleep(Duration::from_millis(100));
        }
    }
    let reason = last.err().map(|failure| failure.to_string());
    let text = format!(
        "volume {} is still open: {}",
        volume.name,
        reason.unwrap_or_default()
    );
    Err(Failure::new(ErrorCode::UnknownOutcome, text))
}

fn is_mounted(point: &Path) -> Result<bool, Failure> {
    let what = "cannot read the open file systems";
    let list = fs::read_to_string("/proc/self/mountinfo").or_fail(ErrorCode::Unavailable, what)?;
    let point = point.to_string_lossy();
    // The fifth field is the place. Ours never contains special characters.
    Ok(list
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(&*point)))
}
