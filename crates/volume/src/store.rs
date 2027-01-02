//! What the server remembers about a volume, and where.

use std::fs::{self, DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

use openssl::rand::rand_bytes;
use qf_kms::Wrapped;
use qf_service::{DATA, RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::statvfs;
use serde::{Deserialize, Serialize};

const WHAT: &str = "cannot read the volumes";

/// Lets the KMS wrap and open keys. `purpose` says what for, and the same words
/// are needed for both.
pub trait Keys {
    /// Wraps a key with the KMS in use at the moment.
    ///
    /// # Errors
    ///
    /// Fails if there is none, or if it does not answer or refuses.
    fn wrap(&self, key: &[u8], purpose: &str) -> Result<Wrapped, Failure>;

    /// Opens a key with the KMS that has wrapped it.
    ///
    /// # Errors
    ///
    /// Fails if it does not answer or refuses.
    fn open(&self, wrapped: &Wrapped, purpose: &str) -> Result<Vec<u8>, Failure>;
}

/// What a Cube manifest says about a volume.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    /// Name of the volume within its Cube.
    pub name: String,
    /// Where the Cube finds it.
    pub path: String,
    /// Size in MiB.
    pub size_mib: u64,
    /// The partition on which it is created, see [`Spec::place`].
    pub partition: Option<String>,
}

/// A volume that exists.
#[derive(Debug, Clone)]
pub struct Volume {
    /// The Cube it belongs to.
    pub cube: Id,
    /// Its name within the Cube.
    pub name: Id,
    /// What was noted about it.
    pub(crate) note: Note,
}

/// The file next to the encrypted data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Note {
    /// Random name that no other volume ever has.
    pub(crate) id: String,
    pub(crate) size_mib: u64,
    pub(crate) key: Wrapped,
    /// The partition with the data. Without one, it lies next to this note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) place: Option<Id>,
}

impl Volume {
    /// Describes a new volume whose content has this key. Nothing is created.
    ///
    /// # Errors
    ///
    /// Fails if the KMS does not wrap the key.
    pub fn with_key(
        cube: &Id,
        name: &Id,
        size_mib: u64,
        key: &[u8],
        keys: &dyn Keys,
    ) -> Result<Self, Failure> {
        let mut id = [0; 16];
        rand_bytes(&mut id).or_fail(ErrorCode::Unavailable, "no random numbers")?;
        let id: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
        let key = keys.wrap(key, &purpose(cube, name, &id))?;
        Ok(Self {
            cube: cube.clone(),
            name: name.clone(),
            note: Note {
                id,
                size_mib,
                key,
                place: None,
            },
        })
    }

    /// The key itself. **Secret.** Only needed to take the volume elsewhere.
    ///
    /// # Errors
    ///
    /// See [`Keys::open`].
    pub fn secret_key(&self, keys: &dyn Keys) -> Result<Vec<u8>, Failure> {
        keys.open(self.key(), &self.purpose())
    }

    /// Finds a volume. `None` if it was never created completely.
    ///
    /// # Errors
    ///
    /// Fails if what is there cannot be understood. It is never replaced then.
    pub fn find(cube: &Id, name: &Id) -> Result<Option<Self>, Failure> {
        let file = folder(cube, name).join(NOTE);
        let data = match fs::read(file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            data => data.or_fail(ErrorCode::Unavailable, WHAT)?,
        };
        let what = format!("the note about volume {name} of cube {cube} is damaged");
        let note = serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, &what)?;
        Ok(Some(Self {
            cube: cube.clone(),
            name: name.clone(),
            note,
        }))
    }

    /// All volumes of one Cube.
    ///
    /// # Errors
    ///
    /// Fails if one of them cannot be read.
    pub fn of(cube: &Id) -> Result<Vec<Self>, Failure> {
        let mut volumes = Vec::new();
        for name in names(&base().join(cube.as_str()))? {
            volumes.extend(Self::find(cube, &name)?);
        }
        Ok(volumes)
    }

    /// All volumes of this server.
    ///
    /// # Errors
    ///
    /// Fails if one of them cannot be read.
    pub fn all() -> Result<Vec<Self>, Failure> {
        let mut volumes = Vec::new();
        for cube in names(&base())? {
            volumes.extend(Self::of(&cube)?);
        }
        Ok(volumes)
    }

    /// Random name that no other volume ever has.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.note.id
    }

    /// Size in MiB.
    #[must_use]
    pub const fn size_mib(&self) -> u64 {
        self.note.size_mib
    }

    /// The KMS that can open it, and the name of the key there.
    #[must_use]
    pub const fn key(&self) -> &Wrapped {
        &self.note.key
    }

    /// Whether it is open at the moment.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.device().exists()
    }

    /// How much of it is filled, in MiB. Only known while it is open.
    #[must_use]
    pub fn filled_mib(&self) -> Option<u64> {
        // Without the file system, the folder shows the disk of the server.
        let device = |path: &Path| fs::metadata(path).ok().map(|data| data.dev());
        let place = self.mount_point();
        if !self.is_open() || device(&place)? == device(place.parent()?)? {
            return None;
        }
        let disk = statvfs(&place).ok()?;
        let used = disk.f_blocks.saturating_sub(disk.f_bfree);
        Some(used.saturating_mul(disk.f_frsize).div_ceil(1024 * 1024))
    }

    pub(crate) fn save(&self) -> Result<(), Failure> {
        let data = serde_json::to_vec_pretty(&self.note);
        let data = data.or_fail(ErrorCode::Invalid, "volume")?;
        store(&folder(&self.cube, &self.name).join(NOTE), &data)
            .or_fail(ErrorCode::Unavailable, "cannot note the volume")
    }

    /// Binds the wrapped key to this volume. Exchanging the notes of two volumes
    /// does not help anybody.
    pub(crate) fn purpose(&self) -> String {
        purpose(&self.cube, &self.name, &self.note.id)
    }

    /// Name of the opened device in the kernel.
    pub(crate) fn mapping(&self) -> String {
        format!("qubefabric-prototype-{}", self.note.id)
    }

    pub(crate) fn device(&self) -> PathBuf {
        Path::new("/dev/mapper").join(self.mapping())
    }

    /// Where the file system appears on the server.
    pub(crate) fn mount_point(&self) -> PathBuf {
        mounts().join(&self.note.id)
    }
}

pub(crate) fn purpose(cube: &Id, name: &Id, id: &str) -> String {
    format!("qubefabric volume {cube} {name} {id}")
}

/// Nobody creates a volume until the returned lock is gone. Needed for changing to
/// another KMS: otherwise a volume could be missed that is just being created.
///
/// # Errors
///
/// Fails if the disk does.
pub fn hold_keys() -> Result<File, Failure> {
    let file = lock_file()?;
    file.lock().or_fail(ErrorCode::Unavailable, "cannot lock")?;
    Ok(file)
}

/// The KMS stays the same until the returned lock is gone.
pub(crate) fn use_keys() -> Result<File, Failure> {
    let file = lock_file()?;
    file.lock_shared()
        .or_fail(ErrorCode::Unavailable, "cannot lock")?;
    Ok(file)
}

fn lock_file() -> Result<File, Failure> {
    let made = DirBuilder::new().recursive(true).mode(0o700).create(base());
    made.and_then(|()| File::create(base().join(".lock")))
        .or_fail(ErrorCode::Unavailable, "cannot lock the volumes")
}

/// Bytes that all volumes take on the disk with this folder, or `None` if that
/// cannot be found out.
#[must_use]
pub fn allocated(folder: &Path) -> Option<u64> {
    let device = folder.metadata().ok()?.dev();
    let files = Volume::all().ok()?;
    let files = files
        .iter()
        .filter_map(|volume| volume.file().metadata().ok());
    let here = files.filter(|data| data.dev() == device);
    Some(here.map(|data| data.len()).sum())
}

pub(crate) const DATA_FILE: &str = "data.luks";
const NOTE: &str = "volume.json";

fn base() -> PathBuf {
    Path::new(DATA).join("volumes")
}

pub(crate) fn mounts() -> PathBuf {
    Path::new(RUN).join("volumes")
}

pub(crate) fn folder(cube: &Id, name: &Id) -> PathBuf {
    base().join(cube.as_str()).join(name.as_str())
}

pub(crate) fn create_folder(cube: &Id, name: &Id) -> Result<(), Failure> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder(cube, name))
        .or_fail(ErrorCode::Unavailable, "cannot create the volume")
}

fn names(folder: &Path) -> Result<Vec<Id>, Failure> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry.or_fail(ErrorCode::Unavailable, WHAT)?.file_name();
        names.extend(name.to_str().and_then(|name| Id::parse(name).ok()));
    }
    names.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    Ok(names)
}

/// Deletes a volume with its data for good. The key goes first: without it the
/// rest is worthless, even if it could be recovered from the disk.
///
/// # Errors
///
/// `Conflict` if it is open.
pub fn delete(volume: &Volume) -> Result<(), Failure> {
    if volume.is_open() {
        let text = format!("volume {} is in use", volume.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let _held = volume.hold()?;
    let place = folder(&volume.cube, &volume.name);
    let what = "cannot delete the volume";
    fs::remove_file(place.join(NOTE)).or_fail(ErrorCode::Unavailable, what)?;
    volume.discard_data();
    fs::remove_dir_all(&place).or_fail(ErrorCode::Unavailable, what)?;
    // Only goes away with the last volume of the Cube.
    let _ = fs::remove_dir(base().join(volume.cube.as_str()));
    Ok(())
}

/// Lets the KMS in use at the moment wrap the key of a volume anew. The data
/// stays as it is, and the Cube may be running.
///
/// # Errors
///
/// Fails if one of the two KMS does not cooperate. The volume then still belongs
/// to the earlier one.
pub fn rewrap(mut volume: Volume, keys: &dyn Keys) -> Result<(), Failure> {
    let purpose = volume.purpose();
    let key = keys.open(volume.key(), &purpose)?;
    volume.note.key = keys.wrap(&key, &purpose)?;
    volume.save()
}
