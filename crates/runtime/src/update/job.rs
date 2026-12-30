//! Updates that were ordered and are not finished.
//!
//! They lie on the disk: neither a restart of the services nor a power failure
//! may forget that a Cube is stopped on purpose. Every change is made under one
//! lock, because orders of people and the work itself meet here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

const WHAT: &str = "cannot read or note an update";

/// What is updated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    /// One Cube gets a new version.
    Cube(Id),
    /// The server restarts.
    Server,
}

/// How far an update has come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase {
    /// It has not begun.
    Waiting,
    /// Nobody new is let in since then, in seconds since the start of the server.
    Emptying(u64),
    /// The Cube is asked to stop.
    Stopping(u64),
    /// Its new version starts, or the server restarts. There is no way back.
    Finishing,
}

/// An update, from the order to its end.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Job {
    pub(super) target: Target,
    /// Random, so that a decision about one job never counts for another one.
    pub(super) name: String,
    /// Start of the server in which the latest step was made.
    pub(super) boot: String,
    pub(crate) phase: Phase,
    /// The manifest of the new version.
    pub(crate) manifest: Option<String>,
    /// The run that is replaced, and its manifest.
    pub(super) former: Option<String>,
    pub(super) former_manifest: Option<String>,
    /// Whether that one was supposed to be started again by itself.
    pub(super) former_wanted: bool,
    /// A person has decided not to wait.
    pub(super) forced: bool,
    /// Connections they have cut off, by Cube.
    pub(super) cut: BTreeMap<Id, Vec<u64>>,
    /// Runs they have given up because they do not react.
    pub(super) kill: BTreeSet<Id>,
    /// They let it continue after the end of the window.
    pub(super) prolonged: bool,
    /// Cubes stopped for this. They only start again when it is over.
    pub(super) stopped: BTreeSet<Id>,
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cube(cube) => write!(f, "cube {cube}"),
            Self::Server => f.write_str("this server"),
        }
    }
}

impl Target {
    /// How it is called in a command.
    pub(super) fn word(&self) -> &str {
        match self {
            Self::Cube(cube) => cube.as_str(),
            Self::Server => "--server",
        }
    }

    /// Name of a file about it. The name of a Cube contains no dot.
    pub(super) fn file(&self) -> String {
        match self {
            Self::Cube(cube) => format!("{cube}.cube"),
            Self::Server => "server".to_owned(),
        }
    }
}

impl Job {
    /// Notes it. Whoever calls this holds the lock.
    pub(super) fn save(&self) -> Result<(), Failure> {
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, WHAT)?;
        store(&path(&self.target), &data).or_fail(ErrorCode::Unavailable, WHAT)
    }

    /// Forgets it. Whoever calls this holds the lock.
    pub(super) fn delete(&self) -> Result<(), Failure> {
        fs::remove_file(path(&self.target)).or_fail(ErrorCode::Unavailable, WHAT)
    }

    /// Fails if somebody has given it up in the meantime.
    pub(crate) fn check(&self) -> Result<(), Failure> {
        if load(&self.target)?.is_some_and(|now| now.name == self.name) {
            return Ok(());
        }
        let text = format!("the update of {} was given up", self.target);
        Err(Failure::new(ErrorCode::Conflict, text))
    }

    /// The manifest with which the former version is started again by itself.
    pub(crate) fn way_back(&self) -> Option<Vec<u8>> {
        let manifest = self.former_manifest.as_ref();
        let manifest = manifest.filter(|_| self.former_wanted);
        manifest.map(|manifest| manifest.clone().into_bytes())
    }
}

/// Keeps everybody else from changing jobs until it is dropped.
pub(super) fn lock() -> Result<File, Failure> {
    folder()?;
    let file = File::create(place().join("lock")).or_fail(ErrorCode::Unavailable, WHAT)?;
    file.lock().or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(file)
}

pub(super) fn load(target: &Target) -> Result<Option<Job>, Failure> {
    match fs::read(path(target)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            let job = serde_json::from_slice(&data);
            job.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
        }
    }
}

/// The job, or a failure if there is none.
pub(super) fn expect(target: &Target) -> Result<Job, Failure> {
    load(target)?.ok_or_else(|| {
        let text = match target {
            Target::Cube(cube) => format!("no update of cube {cube} is under way"),
            Target::Server => "no restart of this server is under way".to_owned(),
        };
        Failure::new(ErrorCode::Invalid, text)
    })
}

/// Changes the job if it still exists. Returns the new state.
pub(super) fn change(job: &Job, change: impl FnOnce(&mut Job)) -> Result<Option<Job>, Failure> {
    let _lock = lock()?;
    let Some(mut now) = load(&job.target)?.filter(|now| now.name == job.name) else {
        return Ok(None);
    };
    change(&mut now);
    now.save()?;
    Ok(Some(now))
}

/// Forgets the job if it still exists.
pub(super) fn remove(job: &Job) -> Result<(), Failure> {
    let _lock = lock()?;
    if load(&job.target)?.is_some_and(|now| now.name == job.name) {
        job.delete()?;
    }
    Ok(())
}

/// All jobs.
pub(super) fn all() -> Result<Vec<Job>, Failure> {
    let entries = match fs::read_dir(place()) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    let mut jobs = Vec::new();
    for entry in entries {
        let name = entry.or_fail(ErrorCode::Unavailable, WHAT)?.file_name();
        let name = name.to_string_lossy();
        let target = match name.strip_suffix(".cube") {
            Some(cube) => Id::parse(cube).ok().map(Target::Cube),
            None => (name == Target::Server.file()).then_some(Target::Server),
        };
        if let Some(target) = target {
            jobs.extend(load(&target)?);
        }
    }
    Ok(jobs)
}

/// Whether this Cube must not start at the moment, because it was stopped for an
/// update.
pub(crate) fn held(cube: &Id) -> Result<bool, Failure> {
    let own = load(&Target::Cube(cube.clone()))?;
    if own.is_some_and(|job| matches!(job.phase, Phase::Stopping(_) | Phase::Finishing)) {
        return Ok(true);
    }
    let server = load(&Target::Server)?;
    Ok(server.is_some_and(|job| job.stopped.contains(cube)))
}

/// Fails if this Cube must not start at the moment.
pub(crate) fn refuse_held(cube: &Id) -> Result<(), Failure> {
    if held(cube)? {
        let text = format!("cube {cube} is stopped for an update, see: qf update list");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(())
}

/// The update of a Cube is over because a person decided to stop it. Returns
/// whether there was one.
pub(crate) fn abandon(cube: &Id) -> Result<bool, Failure> {
    let target = Target::Cube(cube.clone());
    let Some(job) = load(&target)? else {
        return Ok(false);
    };
    remove(&job)?;
    // If that fails, it follows with the next regular renewal.
    let _ = crate::door::open_door(cube);
    Ok(true)
}

/// Opens doors that nobody keeps shut any more, for example because the server
/// lost power while an update was cancelled.
pub(super) fn open_stray_doors() -> Result<(), Failure> {
    for cube in crate::door::shut()? {
        {
            let _lock = lock()?;
            let own = load(&Target::Cube(cube.clone()))?;
            if own.is_some() || load(&Target::Server)?.is_some() {
                continue;
            }
            crate::door::unlock(&cube)?;
        }
        crate::door::callers(&cube)?;
    }
    Ok(())
}

/// Manifests that updates still need.
pub(crate) fn manifests() -> Result<Vec<Vec<u8>>, Failure> {
    let jobs = all()?.into_iter();
    Ok(jobs
        .flat_map(|job| [job.manifest, job.former_manifest])
        .flatten()
        .map(String::into_bytes)
        .collect())
}

/// Creates the folder for everything about updates.
pub(super) fn folder() -> Result<(), Failure> {
    let mut folder = DirBuilder::new();
    let created = folder.recursive(true).mode(0o700).create(place());
    created.or_fail(ErrorCode::Unavailable, WHAT)
}

pub(super) fn place() -> PathBuf {
    Path::new(DATA).join("updates")
}

fn path(target: &Target) -> PathBuf {
    place().join(target.file())
}
