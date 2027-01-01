//! What is supposed to run, independent of what is running.
//!
//! This survives a restart of the server. Why a Cube is not running yet does
//! not: it is found out anew.

use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::cube::{Cube, older};
use crate::manifest::Manifest;
use crate::schedule;

/// Most of a log file that is read for display. A search covers all of it.
const SHOWN: u64 = 256 * 1024;

/// How a Cube was supposed to run before an attempt to change that.
pub(crate) struct Before(Option<Vec<u8>>);

impl Before {
    /// It was supposed to run like this, or not at all.
    pub(crate) const fn of(manifest: Option<Vec<u8>>) -> Self {
        Self(manifest)
    }
}

/// Remembers that the Cube is supposed to run like this.
pub(crate) fn remember(cube: &Cube, manifest: &Manifest) -> Result<Before, Failure> {
    let before = Before(fs::read(cube.wanted_file()).ok());
    // Times that were missed with the former settings do not matter any more.
    schedule::forget(cube)?;
    if manifest.restart || manifest.schedule.is_some() {
        keep(cube, &manifest.source)?;
    } else {
        forget(cube)?;
    }
    Ok(before)
}

/// Everything is as it was before. Returns whether the Cube is supposed to run.
pub(crate) fn restore(cube: &Cube, before: &Before) -> Result<bool, Failure> {
    match &before.0 {
        Some(manifest) => keep(cube, manifest).map(|()| true),
        None => forget(cube).map(|()| false),
    }
}

fn keep(cube: &Cube, manifest: &[u8]) -> Result<(), Failure> {
    let what = "cannot remember that the Cube is supposed to run";
    store(&cube.wanted_file(), manifest).or_fail(ErrorCode::Unavailable, what)
}

/// The Cube is not supposed to run any more. Works on a full disk as well.
pub(crate) fn forget(cube: &Cube) -> Result<(), Failure> {
    note(cube, None);
    match fs::remove_file(cube.wanted_file()) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error).or_fail(
            ErrorCode::Unavailable,
            "cannot note that the Cube is to stop",
        ),
        _ => Ok(()),
    }
}

/// How the Cube is supposed to run. A damaged file is an error and not the same
/// as "it shall not run".
pub(crate) fn manifest(cube: &Cube) -> Result<Manifest, Failure> {
    let text = format!("cube {} is not supposed to run", cube.name());
    match fs::read(cube.wanted_file()) {
        Ok(data) => Manifest::parse(&data),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Err(Failure::new(ErrorCode::Conflict, text))
        }
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, "cannot read the Cube manifest"),
    }
}

/// The manifest of the latest run, if there was one.
pub(crate) fn latest(cube: &Cube) -> Option<Manifest> {
    Manifest::parse(&fs::read(cube.current_file()).ok()?).ok()
}

/// Whether this is how the latest run was started, only perhaps with other
/// space at the end.
pub(crate) fn is_latest(cube: &Cube, manifest: &[u8]) -> bool {
    let latest = fs::read(cube.current_file());
    latest.is_ok_and(|latest| latest.trim_ascii_end() == manifest.trim_ascii_end())
}

/// The manifests that a Cube runs with or would be started with.
#[must_use]
pub fn manifests_in_use(cube: &Cube) -> Vec<Manifest> {
    let files = [cube.current_file(), cube.wanted_file()];
    let found = files.iter().filter_map(|file| fs::read(file).ok());
    found
        .filter_map(|data| Manifest::parse(&data).ok())
        .collect()
}

/// The manifest of the latest run, as written.
///
/// # Errors
///
/// Fails if there was none.
pub fn manifest_of(cube: &Cube) -> Result<String, Failure> {
    fs::read_to_string(cube.current_file()).map_err(|_| {
        let text = format!("cube {} has never been started", cube.name());
        Failure::new(ErrorCode::Invalid, text)
    })
}

/// Notes the manifest of the run that is about to begin.
pub(crate) fn begin(cube: &Cube, manifest: &Manifest) -> Result<(), Failure> {
    let what = "cannot keep the Cube manifest";
    store(&cube.current_file(), &manifest.source).or_fail(ErrorCode::Unavailable, what)
}

/// The manifest from before the latest update, for the way back.
pub(crate) fn former(cube: &Cube) -> Result<Manifest, Failure> {
    let data = fs::read(cube.former_file()).map_err(|_| {
        let text = format!("cube {} has no former version on this server", cube.name());
        Failure::new(ErrorCode::Invalid, text)
    })?;
    Manifest::parse(&data)
}

/// An update has taken place.
pub(crate) fn succeed(cube: &Cube, former: Option<&str>) -> Result<(), Failure> {
    // After a mere restart the way back still leads to the version before.
    let Some(former) = former.filter(|former| !is_latest(cube, former.as_bytes())) else {
        return Ok(());
    };
    let what = "cannot keep the former Cube manifest";
    store(&cube.former_file(), former.as_bytes()).or_fail(ErrorCode::Unavailable, what)
}

/// Notes why a Cube is not running although it is supposed to, or that this is
/// over. Only for display, so a failure changes nothing.
pub(crate) fn note(cube: &Cube, reason: Option<&str>) {
    let file = note_file(cube);
    let Some(reason) = reason else {
        let _ = fs::remove_file(file);
        return;
    };
    if let Some(folder) = file.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(file, reason);
}

pub(crate) fn reason(cube: &Cube) -> Option<String> {
    let reason = fs::read_to_string(note_file(cube)).ok()?;
    cube.is_wanted().then_some(reason)
}

fn note_file(cube: &Cube) -> PathBuf {
    Path::new(RUN).join("waiting").join(cube.name().as_str())
}

/// The latest lines of what the Cube has written to its output, over all runs.
/// With a text to find, only lines that contain it in any spelling.
///
/// # Errors
///
/// Fails if the files cannot be read.
pub fn output(cube: &Cube, last: usize, find: &str) -> Result<String, Failure> {
    lines_of(&cube.log_file(), last, find)
}

/// The files with the output of a Cube: the previous one, which may be missing, and
/// the present one.
#[must_use]
pub fn output_files(cube: &Cube) -> [PathBuf; 2] {
    let log = cube.log_file();
    [older(&log), log]
}

/// The latest lines about commands that people have run in the Cube.
///
/// # Errors
///
/// Fails if the files cannot be read.
pub fn recorded_commands(cube: &Cube, last: usize) -> Result<String, Failure> {
    lines_of(&cube.commands_file(), last, "")
}

fn lines_of(log: &Path, last: usize, find: &str) -> Result<String, Failure> {
    let mut data = Vec::new();
    for path in [older(log), log.to_owned()] {
        let part = end_of(&path, if find.is_empty() { SHOWN } else { u64::MAX });
        data.extend(part.or_fail(ErrorCode::Unavailable, "cannot read the output")?);
    }
    let text = String::from_utf8_lossy(&data);
    let find = find.to_lowercase();
    let fits = |line: &&str| find.is_empty() || line.to_lowercase().contains(&find);
    let lines: Vec<&str> = text.lines().filter(fits).collect();
    Ok(lines[lines.len().saturating_sub(last)..].join("\n"))
}

fn end_of(path: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    let mut file = match fs::File::open(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        file => file?,
    };
    let start = file.metadata()?.len().saturating_sub(most);
    file.seek(SeekFrom::Start(start))?;
    let mut data = Vec::new();
    file.take(most).read_to_end(&mut data)?;
    Ok(data)
}
