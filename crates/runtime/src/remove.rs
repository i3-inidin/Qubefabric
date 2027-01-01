//! Removes a Cube that is not needed any more.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::cube::{Cube, Lock};
use crate::quarantine::refuse_isolated;
use crate::record::Record;
use crate::start::previous;
use crate::status::{Observed, observe};
use crate::update::refuse_held;
use crate::{bundle, given, stock, wanted};

const WHAT: &str = "cannot remove the Cube";

/// Fails if something still needs this Cube, or if it could start again.
///
/// # Errors
///
/// `Conflict` with the reason.
pub fn removable(cube: &Cube) -> Result<(), Failure> {
    let name = cube.name();
    let conflict = |text: String| Err(Failure::new(ErrorCode::Conflict, text));
    let runs = match Record::load(cube)? {
        Some(record) => !matches!(
            observe(cube, &record)?,
            Observed::Recorded(_) | Observed::Gone
        ),
        None => false,
    };
    if runs || cube.is_wanted() {
        return conflict(format!(
            "cube {name} is still supposed to run. Stop it first: qf cube stop {name}"
        ));
    }
    if !cube.exists() {
        let text = format!("there is no cube {name}");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let needing: Vec<String> = Cube::all()?
        .iter()
        .filter(|other| other.is_wanted())
        .filter(|other| wanted::manifest(other).is_ok_and(|manifest| manifest.needs.contains(name)))
        .map(|other| other.name().to_string())
        .collect();
    if !needing.is_empty() {
        return conflict(format!("{} cannot run without it", needing.join(", ")));
    }
    refuse_isolated(cube)?;
    refuse_held(name)
}

/// Removes everything that belongs to a Cube, except for its volumes and what
/// is permitted to it. A later Cube of the same name does not repeat the name of
/// any run.
///
/// # Errors
///
/// Fails if it is not certain that it has ended, or if something needs it.
pub fn remove(cube: &Cube) -> Result<(), Failure> {
    removable(cube)?;
    let _lock = cube.lock(Lock::Start)?;
    removable(cube)?;
    let last = previous(cube)?;
    if let Some(record) = last {
        remember(cube.name(), record.generation).or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    wanted::forget(cube)?;
    given::remove(cube)?;
    bundle::remove(cube)?;
    cube.discard().or_fail(ErrorCode::Unavailable, WHAT)?;
    stock::tidy();
    Ok(())
}

/// The number of the latest run, also if the Cube was removed since then.
pub(crate) fn latest_generation(cube: &Cube, latest: Option<&Record>) -> Result<u64, Failure> {
    if let Some(record) = latest {
        return Ok(record.generation);
    }
    match fs::read_to_string(memory(cube.name())) {
        Ok(text) => text
            .trim()
            .parse()
            .or_fail(ErrorCode::UnknownOutcome, "number of the latest run"),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, "number of the latest run"),
    }
}

fn remember(name: &Id, generation: u64) -> std::io::Result<()> {
    let file = memory(name);
    if let Some(folder) = file.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    store(&file, generation.to_string().as_bytes())
}

fn memory(name: &Id) -> PathBuf {
    Path::new(DATA).join("removed").join(name.as_str())
}
