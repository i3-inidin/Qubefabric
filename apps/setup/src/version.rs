//! The versions of Qubefabric on this server.
//!
//! Each one lies in a folder of its own. The link `current` names the one that
//! is used, `previous` the one before. Exchanging a link is a single step, so
//! there is no moment with half of a version. Cubes that are running keep using
//! the folder they were started from.

use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{NAMES, PROGRAMS, UNIT_FILE};

/// Number of the way in which the data on the disk are written. It increases
/// whenever an earlier version could not read them any more.
pub const FORMAT: u32 = 1;

/// Folder with all versions.
const VERSIONS: &str = "/opt/qubefabric-prototype/versions";
const CURRENT: &str = "current";
const PREVIOUS: &str = "previous";
/// Files next to the programs of a version.
const FORMAT_FILE: &str = "format";
const UNIT_COPY: &str = "unit";

/// One version, whether it is installed or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// Short checksum over all programs.
    pub id: String,
    folder: PathBuf,
}

impl Version {
    /// The one this very program belongs to.
    pub fn own() -> Result<Self, Failure> {
        let what = "cannot find the programs";
        let own = std::env::current_exe().or_fail(ErrorCode::Unavailable, what)?;
        let folder = own.parent().unwrap_or(Path::new("/")).to_owned();
        let mut sums = String::new();
        for name in NAMES {
            let path = folder.join(name);
            let data = fs::read(&path).map_err(|_| {
                let text = format!("the program {} is missing", path.display());
                Failure::new(ErrorCode::Unavailable, text)
            })?;
            sums.push_str(&format!("{name} {}\n", digest(&data)));
        }
        let mut id = digest(sums.as_bytes()).hex();
        id.truncate(12);
        Ok(Self { id, folder })
    }

    /// The one that is used at the moment.
    pub fn current() -> Result<Self, Failure> {
        Self::behind(CURRENT)?.ok_or_else(|| {
            let text = "this installation has no version that could be replaced. Please remove \
                        it and install Qubefabric anew";
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    /// The one before, if there is one.
    pub fn previous() -> Result<Option<Self>, Failure> {
        Self::behind(PREVIOUS)
    }

    fn behind(link: &str) -> Result<Option<Self>, Failure> {
        let target = match fs::read_link(Path::new(PROGRAMS).join(link)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            target => target.or_fail(ErrorCode::Unavailable, "cannot read the version")?,
        };
        let id = target.file_name().unwrap_or_default().to_string_lossy();
        Ok(Some(Self {
            id: id.into_owned(),
            folder: Path::new(PROGRAMS).join(target),
        }))
    }

    /// Whether it lies in its place on this server.
    pub fn is_installed(&self) -> bool {
        self.folder.starts_with(VERSIONS)
    }

    /// Full path of one of its programs.
    pub fn program(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// The way in which it writes its data.
    pub fn format(&self) -> Result<u32, Failure> {
        if !self.is_installed() {
            return Ok(FORMAT);
        }
        let what = "cannot read the version";
        let text = fs::read_to_string(self.folder.join(FORMAT_FILE));
        let text = text.or_fail(ErrorCode::Unavailable, what)?;
        text.trim().parse().or_fail(ErrorCode::Unavailable, what)
    }

    /// Copies it to its place, completely or not at all.
    pub fn install(&self, unit: &str) -> io::Result<Self> {
        let versions = Path::new(VERSIONS);
        make(versions)?;
        let folder = versions.join(&self.id);
        let version = Self {
            id: self.id.clone(),
            folder: folder.clone(),
        };
        if folder.exists() {
            // It is complete, see below, and Cubes may still use it.
            return Ok(version);
        }
        let draft = folder.with_extension("new");
        // Of an interrupted attempt.
        gone(fs::remove_dir_all(&draft))?;
        make(&draft)?;
        for name in NAMES {
            let target = draft.join(name);
            fs::copy(self.program(name), &target)?;
            fs::set_permissions(&target, Permissions::from_mode(0o755))?;
            File::open(&target)?.sync_all()?;
        }
        for (name, text) in [
            (FORMAT_FILE, FORMAT.to_string()),
            (UNIT_COPY, unit.to_owned()),
        ] {
            let mut file = File::create_new(draft.join(name))?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&draft, &folder)?;
        File::open(versions)?.sync_all()?;
        Ok(version)
    }

    /// Whether the entry in systemd is the one of this version.
    pub fn has_unit(&self) -> bool {
        let own = fs::read(self.folder.join(UNIT_COPY));
        own.is_ok_and(|own| fs::read(UNIT_FILE).is_ok_and(|now| now == own))
    }

    /// Uses this version from the next start of the services on. `before` is the
    /// one to return to.
    pub fn choose(&self, before: Option<&Self>) -> io::Result<()> {
        match before {
            Some(before) => before.link(PREVIOUS)?,
            None => gone(fs::remove_file(Path::new(PROGRAMS).join(PREVIOUS)))?,
        }
        self.link(CURRENT)?;
        let unit = fs::read(self.folder.join(UNIT_COPY))?;
        if fs::read(UNIT_FILE).is_ok_and(|now| now == unit) {
            return Ok(());
        }
        let draft = Path::new(UNIT_FILE).with_extension("new");
        let written = fs::write(&draft, unit)
            .and_then(|()| fs::set_permissions(&draft, Permissions::from_mode(0o644)))
            .and_then(|()| File::open(&draft)?.sync_all())
            .and_then(|()| fs::rename(&draft, UNIT_FILE));
        if written.is_err() {
            // Nobody would recognize half a file as our own.
            let _ = fs::remove_file(&draft);
        }
        written
    }

    fn link(&self, name: &str) -> io::Result<()> {
        let folder = Path::new(PROGRAMS);
        let draft = folder.join(format!("{name}.new"));
        let _ = fs::remove_file(&draft);
        symlink(Path::new("versions").join(&self.id), &draft)?;
        fs::rename(&draft, folder.join(name))?;
        File::open(folder)?.sync_all()
    }
}

/// All programs that are running on this server.
pub fn in_use() -> io::Result<BTreeSet<PathBuf>> {
    let mut programs = BTreeSet::new();
    for entry in fs::read_dir("/proc")? {
        // A process may end while one looks at it.
        programs.extend(entry.and_then(|entry| fs::read_link(entry.path().join("exe"))));
    }
    Ok(programs)
}

/// Removes versions that are neither chosen nor used by a running Cube.
pub fn tidy() -> Result<(), Failure> {
    let what = "cannot remove versions that are not used any more";
    let chosen = [Version::current().ok(), Version::previous()?];
    let used = in_use().or_fail(ErrorCode::Unavailable, what)?;
    let folders = used.iter().filter_map(|program| program.parent());
    let mut keep: BTreeSet<PathBuf> = folders.map(Path::to_owned).collect();
    keep.extend(chosen.into_iter().flatten().map(|version| version.folder));
    for entry in fs::read_dir(VERSIONS).or_fail(ErrorCode::Unavailable, what)? {
        let path = entry.or_fail(ErrorCode::Unavailable, what)?.path();
        if !keep.contains(&path) {
            fs::remove_dir_all(&path).or_fail(ErrorCode::Unavailable, what)?;
        }
    }
    Ok(())
}

/// Removes all versions and the links to them.
pub fn remove_all() -> io::Result<()> {
    let folder = Path::new(PROGRAMS);
    for name in [CURRENT, PREVIOUS, "current.new", "previous.new"] {
        gone(fs::remove_file(folder.join(name)))?;
    }
    gone(fs::remove_dir_all(VERSIONS))
}

/// Something that is not there does not have to be removed.
pub fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn make(folder: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o755))
}
