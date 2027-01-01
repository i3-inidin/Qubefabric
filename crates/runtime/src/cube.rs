//! Where a Cube keeps its files, and the locks on them.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, Id, OrFail};

/// Persistent data. The name says that this is not a released version.
const BASE: &str = "/var/lib/qubefabric-prototype/cubes";

/// A Cube, identified by its name. It does not have to exist.
#[derive(Debug, Clone)]
pub struct Cube {
    name: Id,
    folder: PathBuf,
}

/// Copies of all images that were ever started here.
pub const STOCK: &str = "/var/lib/qubefabric-prototype/images";

/// The jobs that exclude each other or prove that somebody is at work.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Lock {
    /// Held while a start is being prepared.
    Start,
    /// Held by the supervisor for as long as it watches the Cube.
    Supervisor,
    /// Held while a person runs a command in the Cube.
    Command,
}

impl Cube {
    /// Names a Cube.
    #[must_use]
    pub fn new(name: Id) -> Self {
        let folder = Path::new(BASE).join(name.as_str());
        Self { name, folder }
    }

    /// The name of the Cube.
    #[must_use]
    pub const fn name(&self) -> &Id {
        &self.name
    }

    /// Name of one particular run. Never used twice.
    pub(crate) fn instance(&self, generation: u64) -> String {
        format!("{}-{generation}", self.name)
    }

    /// The file with the last known state.
    pub(crate) fn record_file(&self) -> PathBuf {
        self.folder.join("state.json")
    }

    /// The manifest of a Cube that is supposed to run. It exists as long as
    /// that is so.
    pub(crate) fn wanted_file(&self) -> PathBuf {
        self.folder.join("wanted.json")
    }

    /// The manifest of the latest run.
    pub(crate) fn current_file(&self) -> PathBuf {
        self.folder.join("current.json")
    }

    /// The manifest of the version before the latest update.
    pub(crate) fn former_file(&self) -> PathBuf {
        self.folder.join("former.json")
    }

    /// Whether the version before its latest update is still there.
    #[must_use]
    pub fn has_former(&self) -> bool {
        self.former_file().exists()
    }

    /// Whether it is supposed to run, even if it does not at the moment.
    #[must_use]
    pub fn is_wanted(&self) -> bool {
        self.wanted_file().exists()
    }

    /// Configuration and file system of the current run.
    pub(crate) fn bundle(&self) -> PathBuf {
        self.folder.join("bundle")
    }

    /// What the program wrote to its output.
    pub(crate) fn log_file(&self) -> PathBuf {
        self.folder.join("output.log")
    }

    /// Exists while it is cut off, and says why.
    pub(crate) fn quarantine_file(&self) -> PathBuf {
        self.folder.join("quarantine.json")
    }

    /// Which commands people have run in it, and what those have said.
    pub(crate) fn commands_file(&self) -> PathBuf {
        self.folder.join("commands.log")
    }

    /// Which connections were opened, ended and refused in the latest run.
    #[must_use]
    pub fn connections_file(&self) -> PathBuf {
        self.folder.join("connections.log")
    }

    /// Exists once the current run has been asked to stop. It disappears
    /// together with the bundle when the run is over.
    pub(crate) fn asked_file(&self) -> PathBuf {
        self.bundle().join("asked-to-stop")
    }

    /// Messages of the container runtime.
    pub(crate) fn runc_log(&self) -> PathBuf {
        self.folder.join("runc.log")
    }

    /// Its messages about programs that were run in addition.
    pub(crate) fn exec_log(&self) -> PathBuf {
        self.folder.join("exec.log")
    }

    /// Which times of its schedule have been dealt with.
    pub(crate) fn turn_file(&self) -> PathBuf {
        self.folder.join("schedule.json")
    }

    /// Whether anything is known about it here.
    #[must_use]
    pub fn exists(&self) -> bool {
        self.folder.is_dir()
    }

    /// Removes the folder. First it gets a name that no Cube can have, so that
    /// an interruption never leaves half a Cube.
    pub(crate) fn discard(&self) -> std::io::Result<()> {
        let rest = Path::new(BASE).join(format!(".removed-{}", self.name));
        match fs::remove_dir_all(&rest) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => fs::rename(&self.folder, &rest)?,
        }
        fs::remove_dir_all(&rest)
    }

    /// Creates the folder. Others may pass through it, but not look inside:
    /// the Cube's own unprivileged user has to reach its file system.
    pub(crate) fn create_folder(&self) -> Result<(), Failure> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o711)
            .create(&self.folder)
            .or_fail(ErrorCode::Unavailable, "cannot create Cube folder")
    }

    /// All Cubes that were ever started on this server.
    ///
    /// # Errors
    ///
    /// Fails if the list cannot be read.
    pub fn all() -> Result<Vec<Self>, Failure> {
        let mut cubes = Vec::new();
        let what = "cannot list Cubes";
        let entries = match fs::read_dir(BASE) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(cubes),
            entries => entries.or_fail(ErrorCode::Unavailable, what)?,
        };
        for entry in entries {
            let entry = entry.or_fail(ErrorCode::Unavailable, what)?;
            if let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|name| Id::parse(name).ok())
            {
                cubes.push(Self::new(name));
            }
        }
        Ok(cubes)
    }

    /// Prevents that two starts choose the same user numbers.
    pub(crate) fn lock_allocation() -> Result<File, Failure> {
        let file = open_lock(&Path::new(BASE).join(".lock"))?;
        file.lock().or_fail(ErrorCode::Unavailable, "cannot lock")?;
        Ok(file)
    }

    /// Takes a lock. It ends with the returned file or with the process.
    pub(crate) fn lock(&self, lock: Lock) -> Result<File, Failure> {
        // Others test the lock for an instant, so one failure means nothing.
        self.lock_within(lock, Duration::from_secs(1))
    }

    /// Takes a lock as soon as others have let go of it.
    pub(crate) fn lock_within(&self, lock: Lock, patience: Duration) -> Result<File, Failure> {
        let file = open_lock(&self.lock_file(lock))?;
        let began = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if began.elapsed() < patience => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => {
                    let text = format!("cube {} is being worked on", self.name);
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                Err(TryLockError::Error(error)) => {
                    return Err(error).or_fail(ErrorCode::Unavailable, "cannot lock Cube");
                }
            }
        }
    }

    /// Whether somebody holds the lock right now. In doubt the answer is yes.
    pub(crate) fn is_locked(&self, lock: Lock) -> bool {
        match File::open(self.lock_file(lock)) {
            Ok(file) => file.try_lock_shared().is_err(),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    fn lock_file(&self, lock: Lock) -> PathBuf {
        self.folder.join(match lock {
            Lock::Start => "start.lock",
            Lock::Supervisor => "supervisor.lock",
            Lock::Command => "command.lock",
        })
    }
}

/// Where the content of a log goes when the file gets too large.
pub(crate) fn older(log: &Path) -> PathBuf {
    log.with_extension("previous.log")
}

/// Creates or empties a file that only root may read. Output and state of a
/// Cube are nobody else's business on this server.
pub(crate) fn create_private(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(path)
}

fn open_lock(path: &Path) -> Result<File, Failure> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .or_fail(ErrorCode::Unavailable, "cannot open lock file")
}
