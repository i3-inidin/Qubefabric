//! Finds out what a Cube is really doing.

use std::fs;

use qf_types::{ErrorCode, Failure};

use crate::cube::{Cube, Lock};
use crate::process::Process;
use crate::record::{End, Phase, Record, boot, now};
use crate::spec;

/// The real state of a Cube.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// A start is being prepared.
    Starting,
    /// The program is running. Whether it does its job is not checked yet.
    Running {
        /// Process number on the server.
        pid: i32,
        /// Seconds since the start.
        seconds: u64,
        /// Memory in use, if the kernel reports it.
        memory_mib: Option<u64>,
        /// Whether somebody watches the Cube and will record its end.
        supervised: bool,
    },
    /// The program has ended and is being cleaned up.
    Ending,
    /// The program has ended.
    Ended(End),
}

/// State of a Cube together with what is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Name of this particular run.
    pub instance: String,
    /// Digest of the image.
    pub image: String,
    /// The key that signed the image.
    pub signer: String,
    /// Short name of the identity of this run.
    pub identity: Option<String>,
    /// Memory limit in MiB.
    pub memory_limit_mib: u64,
    /// What the Cube is doing.
    pub state: State,
}

/// Looks at a Cube.
///
/// # Errors
///
/// Fails if the Cube was never started or its state cannot be determined. An
/// unclear state is never reported as "ended".
pub fn status(cube: &Cube) -> Result<Report, Failure> {
    let record = Record::load(cube)?.ok_or_else(|| {
        let text = format!("cube {} has never been started", cube.name());
        Failure::new(ErrorCode::Invalid, text)
    })?;
    let instance = cube.instance(record.generation);
    let state = match observe(cube, &record)? {
        Observed::Starting => State::Starting,
        Observed::Alive {
            pid, supervised, ..
        } => State::Running {
            pid,
            seconds: started_at(&record).map_or(0, |start| now().saturating_sub(start)),
            memory_mib: memory(&instance),
            supervised,
        },
        Observed::Ending => State::Ending,
        Observed::Gone if record.boot != boot()? => State::Ended(End::ServerRestarted),
        Observed::Gone => State::Ended(End::Unobserved),
        Observed::Recorded(end) => State::Ended(end),
    };
    Ok(Report {
        instance,
        image: record.image,
        signer: record.signer,
        identity: record.identity,
        memory_limit_mib: record.memory_mib,
        state,
    })
}

/// What the record and the kernel say together.
pub(crate) enum Observed {
    /// Somebody is preparing the start.
    Starting,
    /// The very process from the record exists.
    Alive {
        process: Process,
        pid: i32,
        supervised: bool,
    },
    /// The process has ended, the supervisor is still cleaning up.
    Ending,
    /// The process has ended and nobody recorded it.
    Gone,
    /// The end was observed and recorded.
    Recorded(End),
}

pub(crate) fn observe(cube: &Cube, record: &Record) -> Result<Observed, Failure> {
    if let Phase::Ended { end, .. } = &record.phase {
        return Ok(Observed::Recorded(end.clone()));
    }
    // No process survives a restart of the server.
    if record.boot != boot()? {
        return Ok(Observed::Gone);
    }
    match record.phase {
        Phase::Running { pid, ticks, .. } => {
            let process = Process::find(pid, ticks)?;
            let supervised = cube.is_locked(Lock::Supervisor);
            Ok(match process {
                Some(process) => Observed::Alive {
                    process,
                    pid,
                    supervised,
                },
                None if supervised => Observed::Ending,
                None => Observed::Gone,
            })
        }
        _ if cube.is_locked(Lock::Start) || cube.is_locked(Lock::Supervisor) => {
            Ok(Observed::Starting)
        }
        _ => Ok(Observed::Gone),
    }
}

fn started_at(record: &Record) -> Option<u64> {
    match record.phase {
        Phase::Running { started_at, .. } => Some(started_at),
        _ => None,
    }
}

fn memory(instance: &str) -> Option<u64> {
    let path = format!("/sys/fs/cgroup{}/memory.current", spec::cgroup(instance));
    let bytes: u64 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
    Some(bytes.div_ceil(1024 * 1024))
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = match &self.state {
            State::Starting => "starting".to_owned(),
            State::Running { .. } => "running".to_owned(),
            State::Ending => "ending".to_owned(),
            State::Ended(end) => format!("ended, {end}"),
        };
        writeln!(f, "State     {state}")?;
        writeln!(f, "Instance  {}", self.instance)?;
        writeln!(f, "Image     {}", self.image)?;
        write!(f, "Signed by {}", self.signer)?;
        if let Some(identity) = &self.identity {
            write!(f, "\nIdentity  {identity}")?;
        }
        if let State::Running {
            pid,
            seconds,
            memory_mib,
            supervised,
        } = &self.state
        {
            write!(f, "\nProcess   {pid}, for {seconds} s")?;
            if let Some(used) = memory_mib {
                write!(f, "\nMemory    {used} of {} MiB", self.memory_limit_mib)?;
            }
            write!(f, "\nNetwork   none")?;
            if !supervised {
                write!(f, "\nWarning   nobody watches this Cube, stop and start it")?;
            }
        }
        Ok(())
    }
}
