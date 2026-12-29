//! Removes Qubefabric without leaving a trace, and nothing else.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use qf_quorum::{DEVICE, TpmCounter};
use qf_runtime::{Cube, State, Stopped, status, stop};
use qf_service::{DATA, RUN, discard, is_own};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{GROUPS, LINKS, MARK, PROGRAMS, UNIT, UNIT_FILE};
use crate::{confirm, place, say, system};

const WHAT: &str = "cannot remove everything";

/// A run that is not certainly over.
struct Running {
    cube: Cube,
    /// Name of the run, or why it is unclear.
    run: String,
}

/// Shows what would be removed, asks and removes it.
pub fn remove() -> Result<(), Failure> {
    system::as_root()?;
    if !place::has_rest() {
        let text = "Qubefabric is not installed here";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let running = running()?;
    let names: Vec<&str> = running.iter().map(|one| one.run.as_str()).collect();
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
    let kept = clean(&names)?;
    if !kept.is_empty() {
        let kept = kept.join(", ");
        say(&format!(
            "Left in place, because it does not belong to Qubefabric: {kept}"
        ));
    }
    say("Removed. Messages in the system journal remain until the system deletes them.");
    Ok(())
}

/// Removes everything that belongs to an installation, complete or not. Can be
/// repeated after an interruption. Returns what is foreign and stays.
///
/// `confirmed` names the runs that may be ended for this. If there is another
/// one, or if one does not end, nothing is deleted.
pub fn clean(confirmed: &[&str]) -> Result<Vec<String>, Failure> {
    let installed = place::is_own_unit();
    if installed {
        // First the services, so that no new Cube can start.
        system::systemctl(&["stop", UNIT])?;
    }
    if let Err(failure) = end(confirmed) {
        let mut text = format!("{failure}\nNothing was deleted");
        if installed && let Err(rest) = system::systemctl(&["start", UNIT]) {
            text = format!("{text}\nAlso: {rest}");
        }
        return Err(Failure::new(failure.code(), text));
    }
    delete()
}

/// Ends these runs. Afterwards it is certain that none is left.
fn end(confirmed: &[&str]) -> Result<(), Failure> {
    let running = running()?;
    if let Some(new) = running
        .iter()
        .find(|one| !confirmed.contains(&one.run.as_str()))
    {
        let text = format!(
            "{} has started since the confirmation, please look again",
            new.run
        );
        return Err(Failure::new(ErrorCode::Stale, text));
    }
    for Running { cube, run } in running {
        // Asks the program first and gives it its time.
        if !matches!(stop(&cube, true)?, Stopped::Ended(_)) {
            let text = format!("{run} does not end");
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        }
    }
    match self::running()?.first() {
        None => Ok(()),
        Some(one) => {
            let text = format!("{} is still running", one.run);
            Err(Failure::new(ErrorCode::UnknownOutcome, text))
        }
    }
}

fn delete() -> Result<Vec<String>, Failure> {
    let mut kept = Vec::new();
    if place::is_own_unit() {
        system::systemctl(&["disable", UNIT])?;
        fs::remove_file(UNIT_FILE).or_fail(ErrorCode::Unavailable, WHAT)?;
        system::systemctl(&["daemon-reload"])?;
        // Only needed after a crash. Without one there is nothing to reset.
        let _ = system::systemctl(&["reset-failed", UNIT]);
    }
    forget_counter()?;
    for (link, target) in LINKS {
        if place::is_own_link(link, target) {
            fs::remove_file(link).or_fail(ErrorCode::Unavailable, WHAT)?;
        }
    }
    for folder in [DATA, RUN] {
        if is_own(Path::new(folder)) {
            discard(Path::new(folder)).or_fail(ErrorCode::Unavailable, WHAT)?;
        } else if place::exists(folder) {
            kept.push(folder.to_owned());
        }
    }
    // The mark goes last: until then the rest is recognized as our own.
    if place::is_installed() {
        // The kernel only removes an empty group.
        gone(fs::remove_dir(GROUPS)).or_fail(ErrorCode::Unavailable, WHAT)?;
        for name in place::NAMES {
            gone(fs::remove_file(Path::new(PROGRAMS).join(name)))
                .or_fail(ErrorCode::Unavailable, WHAT)?;
        }
        fs::remove_file(MARK).or_fail(ErrorCode::Unavailable, WHAT)?;
        match fs::remove_dir(PROGRAMS) {
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
                kept.push(PROGRAMS.to_owned());
            }
            result => result.or_fail(ErrorCode::Unavailable, WHAT)?,
        }
    }
    Ok(kept)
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

fn running() -> Result<Vec<Running>, Failure> {
    let mut found = Vec::new();
    if !is_own(Path::new(DATA)) {
        return Ok(found);
    }
    for cube in Cube::all()? {
        let run = match status(&cube) {
            Ok(report) if matches!(report.state, State::Ended(_)) => continue,
            Ok(report) => report.instance,
            // It was never started.
            Err(failure) if failure.code() == ErrorCode::Invalid => continue,
            // Whatever is not certainly over is treated as running.
            Err(failure) => format!("{} ({failure})", cube.name()),
        };
        found.push(Running { cube, run });
    }
    Ok(found)
}

/// Something that is not there does not have to be removed.
fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
