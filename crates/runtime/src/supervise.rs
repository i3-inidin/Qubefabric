//! Accompanies one run of a Cube from its first to its last moment.
//!
//! The supervisor is a process of its own. It outlives the command that
//! started the Cube, keeps the output, observes the end and cleans up.

use std::io::{PipeReader, Write, pipe};
use std::os::unix::fs::fchown;
use std::thread;

use qf_types::{Digest, ErrorCode, Failure, Generation, OrFail};
use rustix::process::{Pid, WaitOptions, getpid, set_child_subreaper, setsid, waitpid};

use crate::admission::{Admission, Run};
use crate::cleanup::clean_up;
use crate::cube::{Cube, Lock};
use crate::keeper::Keeper;
use crate::limits::Limits;
use crate::post::Post;
use crate::process::start_ticks;
use crate::record::{End, Phase, Record, now};
use crate::{health, log, runc, wanted};

/// Answer to the waiting start command once the program is running.
pub(crate) const STARTED: &str = "started";

/// Runs the prepared Cube until it ends. Writes one line to `answer`: either
/// that the program is running or why it is not.
///
/// # Errors
///
/// Fails if the end could not be cleaned up or recorded. The Cube is then not
/// reported as ended by [`crate::status()`] until that has been made up for.
pub fn supervise(
    cube: &Cube,
    admission: &impl Admission,
    mut answer: impl Write,
) -> Result<(), Failure> {
    let _lock = cube.lock(Lock::Supervisor)?;
    let mut record = Record::load(cube)?
        .filter(|record| matches!(record.phase, Phase::Starting))
        .ok_or_else(|| Failure::new(ErrorCode::Conflict, "no start is prepared"))?;
    let instance = cube.instance(record.generation);

    // What the start command has just noted.
    let manifest = wanted::latest(cube);
    let limits = Limits::of(manifest.as_ref());
    let (pid, output, keeper) = match begin(cube, admission, &mut record, &instance, limits) {
        Ok(running) => running,
        Err(failure) => {
            // The start command cleans up and records the reason.
            let text = failure.to_string().replace('\n', " ");
            let _ = writeln!(answer, "{text}");
            return Err(failure);
        }
    };
    let file = cube.log_file();
    let name = instance.clone();
    let writer = thread::spawn(move || log::keep(output, &file, &name, limits.output));
    let check = manifest.and_then(|manifest| manifest.health);
    let process = pid.as_raw_nonzero().get();
    let verdict = check.map(|check| health::accompany(cube, &record, process, check));
    // The start command may have been interrupted. The Cube runs regardless.
    let _ = writeln!(answer, "{STARTED}");
    let _ = answer.flush();
    drop(answer);

    let end = wait(pid)?;
    let end = verdict
        .and_then(|one| one.take())
        .map_or(end, End::Unhealthy);
    health::forget(cube);
    keeper.end();
    // First clean up, then record. "Ended" thus also means "nothing is left".
    clean_up(cube, &instance)?;
    let _ = writer.join();
    record.finish(cube, end)
}

fn begin(
    cube: &Cube,
    admission: &impl Admission,
    record: &mut Record,
    instance: &str,
    limits: Limits,
) -> Result<(Pid, PipeReader, Keeper), Failure> {
    // Independent of the terminal, and parent of the program that runc leaves
    // behind. Only a parent learns how a process ended.
    setsid().or_fail(ErrorCode::Unavailable, "cannot leave the terminal")?;
    set_child_subreaper(Some(getpid())).or_fail(ErrorCode::Unavailable, "cannot supervise")?;

    // Without an identity there will not even be a process.
    let papers = admission.admit(&Run {
        cube: cube.name().clone(),
        instance: record.instance.clone(),
        generation: Generation::new(record.generation),
        image: Digest::parse(&record.image).or_fail(ErrorCode::UnknownOutcome, "Cube state")?,
        signer: record.signer.clone(),
        boot: record.boot.clone(),
    })?;
    record.identity = Some(papers.name());

    let (reader, writer) = pipe().or_fail(ErrorCode::Unavailable, "cannot connect output")?;
    // Many programs open their output a second time by name, for example nginx
    // with /dev/stdout. That needs the Cube's user to be the owner.
    fchown(&writer, record.user, None)
        .or_fail(ErrorCode::Unavailable, "cannot hand over output")?;
    let number = runc::create(cube, instance, writer)?;
    limits.slow_disk(instance)?;
    let gone = || Failure::new(ErrorCode::Invalid, "the prepared process has ended");
    let pid = Pid::from_raw(number).ok_or_else(gone)?;
    record.phase = Phase::Running {
        pid: number,
        ticks: start_ticks(number)?,
        started_at: now(),
    };
    // Recorded before the program runs: it can never run unknown to anyone.
    record.save(cube)?;
    // There is never a moment in which the program runs without its endpoint.
    let post = Post::of(cube, instance, number, record.first_user, limits.network);
    let keeper = Keeper::start(post, papers)?;
    if let Err(failure) = runc::start(cube, instance) {
        keeper.end();
        return Err(failure);
    }
    Ok((pid, reader, keeper))
}

fn wait(pid: Pid) -> Result<End, Failure> {
    loop {
        match waitpid(Some(pid), WaitOptions::empty()) {
            Ok(Some((_, status))) => {
                if let Some(code) = status.exit_status() {
                    return Ok(End::Exit(code));
                }
                if let Some(signal) = status.terminating_signal() {
                    return Ok(End::Signal(signal));
                }
            }
            Ok(None) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => {
                return Err(error).or_fail(ErrorCode::UnknownOutcome, "cannot observe the end");
            }
        }
    }
}
