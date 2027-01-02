//! Removes Qubefabric without leaving a trace, and nothing else.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_audit::location;
use qf_chip::{Chip, DEVICE};
use qf_quorum::{TpmCounter, relies_on_counter};
use qf_runtime::{Cube, State, Stopped, end_gateway, status, stop};
use qf_service::{DATA, RUN, Service, discard, is_own};
use qf_storage::leave;
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::process::{Pid, Signal, kill_process};

use crate::mounts::release;
use crate::place::{GROUPS, LINKS, MARK, PROGRAMS, UNIT, UNIT_FILE};
use crate::version::{gone, remove_all};
use crate::{confirm, place, say, system};

const WHAT: &str = "cannot remove everything";
const UNFINISHED: &str = "work of Qubefabric in the background is not over";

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
    await_software()?;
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
    let audit = moved_logs().unwrap_or_else(|| Path::new(DATA).join("audit"));
    let audit = audit.display();
    confirm(&format!(
        "Remove    Qubefabric with all its programs, services and links\n\
         Cubes     {cubes}\n\
         Data      {DATA} is deleted for good, with all accounts,\n\
         \u{20}         trusted keys, all volumes, output of Cubes and the audit. To keep the audit,\n\
         \u{20}         copy {audit} first\n\
         Unchanged packages, users and settings of this server, your images and keys"
    ))?;
    for note in clean(&names)? {
        say(&note);
    }
    say("Removed. Messages in the system journal remain until the system deletes them.");
    Ok(())
}

/// Removes everything that belongs to an installation, complete or not. Can be
/// repeated after an interruption. Returns one sentence about everything that
/// stays.
///
/// `confirmed` names the runs that may be ended for this. If there is another
/// one, or if one does not end, nothing is deleted.
pub fn clean(confirmed: &[&str]) -> Result<Vec<String>, Failure> {
    let installed = place::is_own_unit();
    if installed {
        // First the services, so that no new Cube can start.
        system::systemctl(&["stop", UNIT])?;
    }
    if let Err(failure) = end(confirmed).and_then(|()| end_work()) {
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
        if matches!(stop(&cube, true)?, Stopped::StillRunning { .. }) {
            let text = format!("{run} does not end");
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        }
    }
    match self::running()?.first() {
        None => end_gateway().and_then(|()| remove_groups()),
        Some(one) => {
            let text = format!("{} is still running", one.run);
            Err(Failure::new(ErrorCode::UnknownOutcome, text))
        }
    }
}

/// Waits until nobody exchanges the software any more. An update looks after the
/// services for a while, and would start them again in the middle of this.
fn await_software() -> Result<(), Failure> {
    for round in 0..900 {
        let mut all = workers()?.into_iter();
        if !all.any(|(_, duty)| duty.starts_with("system-work")) {
            return Ok(());
        }
        if round == 0 {
            say("An update is just being finished. One moment …");
        }
        sleep(Duration::from_millis(100));
    }
    let text = "the software of this server is being updated. Please wait for that";
    Err(Failure::new(ErrorCode::Conflict, text))
}

/// Ends work in the background, such as a backup. It is made to outlive the services,
/// and would write to the data again.
fn end_work() -> Result<(), Failure> {
    for _ in 0..100 {
        let all = workers()?;
        if all.is_empty() {
            return Ok(());
        }
        for (process, duty) in all {
            if duty.starts_with("system-work packages") {
                let text = "packages of the system are being installed. Please wait for that";
                return Err(Failure::new(ErrorCode::Conflict, text));
            }
            // It may have ended already.
            let _ = kill_process(process, Signal::KILL);
        }
        sleep(Duration::from_millis(100));
    }
    Err(Failure::new(ErrorCode::UnknownOutcome, UNFINISHED))
}

/// Programs of Qubefabric that run on their own, and what they do.
fn workers() -> Result<Vec<(Pid, String)>, Failure> {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").or_fail(ErrorCode::UnknownOutcome, UNFINISHED)? {
        let path = entry.or_fail(ErrorCode::UnknownOutcome, UNFINISHED)?.path();
        let number = path.file_name().and_then(|name| name.to_str());
        let number = number.and_then(|name| name.parse().ok());
        let Some(process) = number.and_then(Pid::from_raw) else {
            continue;
        };
        if is_worker(&fs::read_link(path.join("exe")).unwrap_or_default()) {
            let words = fs::read(path.join("cmdline")).unwrap_or_default();
            let words = String::from_utf8_lossy(&words).into_owned();
            let duty: Vec<&str> = words.split('\0').skip(1).collect();
            found.push((process, duty.join(" ")));
        }
    }
    Ok(found)
}

/// Whether this is the program that does such work, of whatever version. If its file
/// is gone, the kernel adds that to the name.
fn is_worker(program: &Path) -> bool {
    let name = program.file_name().and_then(|name| name.to_str());
    program.starts_with(PROGRAMS) && name.is_some_and(|name| name.starts_with("qf-runtime"))
}

/// If the supervisor of a Cube disappears, the resource group of the run stays
/// behind. The kernel only removes an empty one, so this also proves once more
/// that nothing is running.
fn remove_groups() -> Result<(), Failure> {
    if !place::is_installed() || !place::exists(GROUPS) {
        return Ok(());
    }
    let what = "cannot look for remaining processes";
    for entry in fs::read_dir(GROUPS).or_fail(ErrorCode::UnknownOutcome, what)? {
        let path = entry.or_fail(ErrorCode::UnknownOutcome, what)?.path();
        if path.is_dir() {
            let what = format!("processes may be left in {}", path.display());
            gone(fs::remove_dir(&path)).or_fail(ErrorCode::UnknownOutcome, &what)?;
        }
    }
    Ok(())
}

/// Takes back what the server was protected with.
fn unprotect() -> Result<(), Failure> {
    let nft = Path::new("/usr/sbin/nft");
    if nft.is_file() {
        // Usually there is no such table.
        let _ = Command::new(nft)
            .args(["delete", "table", "inet", "qubefabric_guard"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let ssh = "/etc/ssh/sshd_config.d/10-qubefabric.conf";
    let changed = place::exists(ssh);
    for file in [ssh, "/etc/sysctl.d/90-qubefabric.conf"] {
        gone(fs::remove_file(file)).or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    if changed {
        system::systemctl(&["try-reload-or-restart", "ssh.service"])?;
    }
    Ok(())
}

fn delete() -> Result<Vec<String>, Failure> {
    unprotect()?;
    let mut kept = Vec::new();
    if place::is_own_unit() {
        system::systemctl(&["disable", UNIT])?;
        fs::remove_file(UNIT_FILE).or_fail(ErrorCode::Unavailable, WHAT)?;
        system::systemctl(&["daemon-reload"])?;
        // Only needed after a crash. Without one there is nothing to reset.
        let _ = system::systemctl(&["reset-failed", UNIT]);
    }
    let mut notes: Vec<String> = forget_counter().into_iter().collect();
    for (link, target) in LINKS {
        if place::is_own_link(link, target) {
            fs::remove_file(link).or_fail(ErrorCode::Unavailable, WHAT)?;
        }
    }
    // Named by a file in the data, so this comes first.
    if let Some(folder) = moved_logs() {
        discard(&folder).or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    if is_own(Path::new(RUN)) {
        release(RUN)?;
    }
    if is_own(Path::new(DATA)) {
        let partitions: Vec<String> = leave()?.iter().map(ToString::to_string).collect();
        if !partitions.is_empty() {
            notes.push(format!(
                "These partitions stay with everything on them except for volumes: {}. \
                 They appear again if Qubefabric is installed once more",
                partitions.join(", ")
            ));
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
        remove_all().or_fail(ErrorCode::Unavailable, WHAT)?;
        fs::remove_file(MARK).or_fail(ErrorCode::Unavailable, WHAT)?;
        match fs::remove_dir(PROGRAMS) {
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
                kept.push(PROGRAMS.to_owned());
            }
            result => result.or_fail(ErrorCode::Unavailable, WHAT)?,
        }
    }
    if !kept.is_empty() {
        let kept = kept.join(", ");
        notes.push(format!(
            "Left in place, because it does not belong to Qubefabric: {kept}"
        ));
    }
    Ok(notes)
}

/// Removes the counter from the security chip, if there is one. A chip that does
/// not cooperate must not keep anybody from removing the rest. What stays in it
/// is returned as a sentence.
fn forget_counter() -> Option<String> {
    let harmless = "It does no harm, and a new installation takes it over";
    if !Path::new(DEVICE).exists() {
        let folder = Service::Local.data()?;
        return relies_on_counter(&folder).then(|| {
            format!("The security chip cannot be reached, so the counter in it stays. {harmless}")
        });
    }
    let result = match Chip::device().and_then(TpmCounter::open) {
        Ok(Some(counter)) => counter.remove(),
        // A foreign entry stays where it is.
        Ok(None) => Ok(()),
        Err(failure) if failure.code() == ErrorCode::Conflict => Ok(()),
        Err(failure) => Err(failure),
    };
    let failure = result.err()?;
    Some(format!(
        "If there is a counter in the security chip, it stays: {failure}. {harmless}"
    ))
}

/// The logs, if they lie outside of the data.
fn moved_logs() -> Option<PathBuf> {
    let folder = location().ok()?;
    (!folder.starts_with(DATA) && is_own(&folder)).then_some(folder)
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
