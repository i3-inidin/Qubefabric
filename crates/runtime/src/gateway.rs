//! Keeps the gateway to the internet running.
//!
//! Like a Cube, it does not depend on the services: if `qf-host` ends, visitors
//! and Cubes do not notice.

use std::fs::{self, DirBuilder, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Generation, Id, OrFail};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process, set_parent_process_death_signal};

use crate::admission::Papers;
use crate::group::{self, EndpointGroup};
use crate::keeper::Keeper;
use crate::post::{Kind, Post};
use crate::refresh::remove_places;

const WHAT: &str = "cannot start the gateway to the internet";
/// Without it, nothing has ever run here.
const GROUPS: &str = "/sys/fs/cgroup/qubefabric-prototype";
/// Before the next attempt, for example while nobody administers this server.
const PAUSE: Duration = Duration::from_secs(2);

/// Keeps the gateway running, forever. If another process already does that, this
/// one waits until it takes its place.
///
/// # Errors
///
/// Fails if the kernel does not cooperate at the beginning.
pub fn keep_gateway(admit: impl Fn() -> Result<Box<dyn Papers>, Failure>) -> Result<(), Failure> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder())
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    // Whoever only waits goes together with `qf-host`.
    set_parent_process_death_signal(Some(Signal::TERM)).or_fail(ErrorCode::Unavailable, WHAT)?;
    let lock = File::create(folder().join("lock")).or_fail(ErrorCode::Unavailable, WHAT)?;
    lock.lock().or_fail(ErrorCode::Unavailable, WHAT)?;
    set_parent_process_death_signal(None).or_fail(ErrorCode::Unavailable, WHAT)?;
    // Whoever has to end it finds it here.
    let own = std::process::id().to_string();
    fs::write(process_file(), own).or_fail(ErrorCode::Unavailable, WHAT)?;
    group::prepare()?;
    group::enable()?;
    let mut problem = String::new();
    let papers = loop {
        match admit() {
            Ok(papers) => break papers,
            Err(failure) => {
                let text = failure.to_string();
                if text != problem {
                    let _ = writeln!(std::io::stderr(), "qf-runtime gateway: {text}");
                    note_problem(Some(&text));
                    problem = text;
                }
            }
        }
        std::thread::sleep(PAUSE);
    };
    let post = Post {
        service: Id::internet(),
        instance: Id::internet().to_string(),
        log: internet_log(),
        kind: Kind::Gateway,
        pace: None,
    };
    // If it fails, `qf-host` begins anew with a fresh process.
    let _keeper = Keeper::start(post, papers)
        .inspect_err(|failure| note_problem(Some(&failure.to_string())))?;
    // It works on its own from here on.
    loop {
        std::thread::park();
    }
}

/// Notes what does not work at the gateway, for everybody who looks at the
/// server. Only for display, so a failure changes nothing.
pub(crate) fn note_problem(problem: Option<&str>) {
    let file = folder().join("problem");
    let _ = match problem {
        Some(problem) => fs::write(file, problem),
        None => fs::remove_file(file),
    };
}

/// What does not work at the gateway, if something does not.
#[must_use]
pub fn gateway_problem() -> Option<String> {
    let problem = fs::read_to_string(folder().join("problem")).ok();
    problem.filter(|_| has_gateway())
}

/// The number for the next run. It is stored before it is used, so no number is
/// ever used twice.
///
/// # Errors
///
/// Fails if it cannot be stored.
pub fn next_gateway() -> Result<Generation, Failure> {
    let file = folder().join("generation");
    let last = match fs::read_to_string(&file) {
        Err(error) if error.kind() == ErrorKind::NotFound => 0,
        text => text
            .or_fail(ErrorCode::Unavailable, WHAT)?
            .trim()
            .parse()
            .or_fail(ErrorCode::UnknownOutcome, WHAT)?,
    };
    let next: u64 = last + 1;
    store(&file, next.to_string().as_bytes()).or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(Generation::new(next))
}

/// Number of the latest run, and when it began.
pub(crate) fn latest_gateway() -> Option<(u64, SystemTime)> {
    let file = folder().join("generation");
    let number = fs::read_to_string(&file).ok()?.trim().parse().ok()?;
    Some((number, file.metadata().ok()?.modified().ok()?))
}

/// Which connections to and from the internet were opened, ended and refused.
#[must_use]
pub fn internet_log() -> PathBuf {
    folder().join("connections.log")
}

/// Whether somebody keeps the gateway running.
#[must_use]
pub fn has_gateway() -> bool {
    File::open(folder().join("lock")).is_ok_and(|lock| lock.try_lock_shared().is_err())
}

/// The process that keeps the gateway running.
pub(crate) fn gateway_process() -> Option<i32> {
    let number = fs::read_to_string(process_file()).ok();
    number.filter(|_| has_gateway())?.trim().parse().ok()
}

/// Ends the gateway with all its connections. If `qf-host` is running, the next
/// one starts at once.
///
/// # Errors
///
/// `UnknownOutcome` if something of it may be left.
pub fn end_gateway() -> Result<(), Failure> {
    kill_gateway()?;
    if !Path::new(GROUPS).exists() {
        return Ok(());
    }
    EndpointGroup::of(Id::internet().as_str()).end()?;
    remove_places(&Id::internet())
}

/// Ends its process. What is left of it is cleared up by the next one.
pub(crate) fn kill_gateway() -> Result<(), Failure> {
    let what = "cannot end the gateway to the internet";
    if has_gateway() {
        let number = gateway_process().and_then(Pid::from_raw);
        let number = number.ok_or_else(|| Failure::new(ErrorCode::UnknownOutcome, what))?;
        match kill_process(number, Signal::KILL) {
            // It has just ended by itself.
            Ok(()) | Err(Errno::SRCH) => {}
            Err(error) => return Err(error).or_fail(ErrorCode::UnknownOutcome, what),
        }
    }
    Ok(())
}

fn process_file() -> PathBuf {
    folder().join("process")
}

fn folder() -> PathBuf {
    Path::new(DATA).join("gateway")
}
