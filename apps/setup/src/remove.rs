//! Removes Qubefabric without leaving a trace.

use std::fs;
use std::io;
use std::path::Path;

use qf_quorum::{DEVICE, TpmCounter};
use qf_runtime::{Cube, State, Stopped, status, stop};
use qf_service::{DATA, RUN};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{LINKS, MARK, PROGRAMS, UNIT, UNIT_FILE};
use crate::{confirm, place, say, system};

/// Resource groups of the Cubes.
const GROUPS: &str = "/sys/fs/cgroup/qubefabric-prototype";

/// Shows what would be removed, asks and removes it.
pub fn remove() -> Result<(), Failure> {
    system::as_root()?;
    if !place::is_installed() && !place::exists(DATA) {
        let text = "Qubefabric is not installed here";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let running = running()?;
    let names: Vec<String> = running.iter().map(|cube| cube.name().to_string()).collect();
    let cubes = if names.is_empty() {
        "none is running".to_owned()
    } else {
        format!(
            "{}\n\
             \u{20}         They are asked to stop first. Whoever takes too long is ended,\n\
             \u{20}         and unsaved work is lost",
            names.join(", ")
        )
    };
    confirm(&format!(
        "Remove    Qubefabric with all its programs, services and links\n\
         Cubes     {cubes}\n\
         Data      {DATA} is deleted for good, with all accounts,\n\
         \u{20}         trusted keys, output of Cubes and the audit. To keep the audit,\n\
         \u{20}         copy {DATA}/audit first\n\
         Unchanged packages, users and settings of this server, your images and keys"
    ))?;
    clean()?;
    say("Removed. Messages in the system journal remain until the system deletes them.");
    Ok(())
}

/// Removes everything that belongs to an installation, complete or not. Can be
/// repeated after an interruption.
pub fn clean() -> Result<(), Failure> {
    let what = "cannot remove everything";
    // First the services, so that no new Cube can start.
    if place::is_own_unit() {
        system::systemctl(&["disable", "--now", UNIT])?;
        fs::remove_file(UNIT_FILE).or_fail(ErrorCode::Unavailable, what)?;
        system::systemctl(&["daemon-reload"])?;
        // Only needed after a crash. Without one there is nothing to reset.
        let _ = system::systemctl(&["reset-failed", UNIT]);
    }
    for cube in running()? {
        if !matches!(stop(&cube, false), Ok(Stopped::Ended(_))) {
            stop(&cube, true)?;
        }
    }
    forget_counter()?;
    for (link, target) in LINKS {
        if place::is_own_link(link, target) {
            fs::remove_file(link).or_fail(ErrorCode::Unavailable, what)?;
        }
    }
    for folder in [DATA, RUN] {
        gone(fs::remove_dir_all(folder)).or_fail(ErrorCode::Unavailable, what)?;
    }
    gone(fs::remove_dir(GROUPS)).or_fail(ErrorCode::Unavailable, what)?;
    // The mark goes last: until then the rest is recognized as our own.
    if place::is_installed() {
        for name in place::NAMES {
            gone(fs::remove_file(Path::new(PROGRAMS).join(name)))
                .or_fail(ErrorCode::Unavailable, what)?;
        }
        fs::remove_file(MARK).or_fail(ErrorCode::Unavailable, what)?;
        fs::remove_dir(PROGRAMS).or_fail(ErrorCode::Unavailable, what)?;
    }
    Ok(())
}

/// Removes the counter from the security chip, if there is one.
pub fn forget_counter() -> Result<(), Failure> {
    if !Path::new(DEVICE).exists() {
        return Ok(());
    }
    match TpmCounter::device().and_then(TpmCounter::open) {
        Ok(Some(counter)) => counter.remove(),
        // A foreign entry stays where it is.
        Ok(None) => Ok(()),
        Err(failure) if failure.code() == ErrorCode::Conflict => Ok(()),
        Err(failure) => Err(failure),
    }
}

fn running() -> Result<Vec<Cube>, Failure> {
    let mut cubes = Cube::all()?;
    cubes.retain(|cube| {
        // Whatever is not certainly over is treated as running.
        !matches!(status(cube).map(|report| report.state), Ok(State::Ended(_)))
    });
    Ok(cubes)
}

/// Something that is not there does not have to be removed.
fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
