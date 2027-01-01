//! Finds out what a Cube is really doing.

use qf_service::boot;
use qf_types::{ErrorCode, Failure};

use crate::cube::{Cube, Lock};
use crate::group::{is_occupied, memory, processor};
use crate::health::{Health, health};
use crate::label::Label;
use crate::process::Process;
use crate::quarantine::{Quarantine, quarantine};
use crate::record::{End, Phase, Record, now};
use crate::schedule::{Planned, planned};
use crate::wanted;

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
    /// How much protection its data needs.
    pub label: Label,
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
    /// Why it is not running although it is supposed to.
    pub waiting: Option<String>,
    /// Whether it does its job, if its manifest says how to find out.
    pub health: Option<Health>,
    /// Whether it is cut off, and why.
    pub quarantine: Option<Quarantine>,
    /// When it runs, if not always.
    pub planned: Option<Planned>,
}

/// Looks at a Cube.
///
/// # Errors
///
/// Fails if the Cube was never started or its state cannot be determined. An
/// unclear state is never reported as "ended".
pub fn status(cube: &Cube) -> Result<Report, Failure> {
    let record = Record::load(cube)?.ok_or_else(|| {
        let waits = wanted::reason(cube).map(|reason| format!("\nIt waits: {reason}"));
        let text = format!("cube {} has never been started", cube.name());
        Failure::new(ErrorCode::Invalid, text + &waits.unwrap_or_default())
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
        Observed::Remains => return Err(unclear(cube)),
        Observed::Gone if record.boot != boot()? => State::Ended(End::ServerRestarted),
        Observed::Gone => State::Ended(End::Unobserved),
        Observed::Recorded(end) => State::Ended(end),
    };
    let health = matches!(state, State::Running { .. }).then(|| health(cube, &instance));
    Ok(Report {
        health: health.flatten(),
        quarantine: quarantine(cube)?,
        planned: planned(cube),
        instance,
        label: record.label,
        image: record.image,
        signer: record.signer,
        identity: record.identity,
        memory_limit_mib: record.memory_mib,
        state,
        waiting: wanted::reason(cube),
    })
}

/// What a run has used so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consumed {
    /// Name of the run.
    pub instance: String,
    /// Processor time in microseconds.
    pub microseconds: u64,
    /// Memory at this moment in MiB.
    pub memory_mib: u64,
}

/// What the present run of a Cube uses, or nothing if there is none.
#[must_use]
pub fn consumed(cube: &Cube) -> Option<Consumed> {
    let record = Record::load(cube).ok()??;
    let instance = cube.instance(record.generation);
    Some(Consumed {
        microseconds: processor(&instance)?,
        memory_mib: memory(&instance)?,
        instance,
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
    /// The recorded process is not there, but something of the run still is.
    Remains,
    /// Certainly nothing is running any more, but nobody recorded the end.
    Gone,
    /// The end was observed and recorded.
    Recorded(End),
}

pub(crate) fn observe(cube: &Cube, record: &Record) -> Result<Observed, Failure> {
    look(cube, record, cube.is_locked(Lock::Start))
}

/// For whoever holds the lock for starts: nobody else can be preparing one.
pub(crate) fn observe_alone(cube: &Cube, record: &Record) -> Result<Observed, Failure> {
    look(cube, record, false)
}

fn look(cube: &Cube, record: &Record, preparing: bool) -> Result<Observed, Failure> {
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
                None => leftover(cube, record)?,
            })
        }
        _ if preparing || cube.is_locked(Lock::Supervisor) => Ok(Observed::Starting),
        _ => leftover(cube, record),
    }
}

/// Asks the kernel whether the resource group of the run still has processes.
/// That is certain even if nobody wrote down which ones they are.
fn leftover(cube: &Cube, record: &Record) -> Result<Observed, Failure> {
    Ok(if is_occupied(&cube.instance(record.generation))? {
        Observed::Remains
    } else {
        Observed::Gone
    })
}

pub(crate) fn unclear(cube: &Cube) -> Failure {
    let name = cube.name();
    let text = format!(
        "the state of cube {name} is unclear: its program was not found, but processes of this \
         run still exist. To end them: qf cube stop {name} --force"
    );
    Failure::new(ErrorCode::UnknownOutcome, text)
}

fn started_at(record: &Record) -> Option<u64> {
    match record.phase {
        Phase::Running { started_at, .. } => Some(started_at),
        _ => None,
    }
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
        if let Some(reason) = &self.waiting {
            writeln!(f, "Waiting   {}", reason.replace('\n', "\n          "))?;
        }
        if let Some(quarantine) = &self.quarantine {
            writeln!(f, "Cut off   {quarantine}")?;
        }
        if let Some(health) = &self.health {
            writeln!(f, "Health    {health}")?;
        }
        if let Some(planned) = &self.planned {
            writeln!(f, "Times     {}", planned.times)?;
            let next = planned.next.as_deref().unwrap_or("unknown");
            writeln!(f, "Next      {next}")?;
        }
        writeln!(f, "Instance  {}", self.instance)?;
        writeln!(f, "Label     {}, {}", self.label, self.label.boundary())?;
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
            if !supervised {
                write!(f, "\nWarning   nobody watches this Cube, stop and start it")?;
            }
        }
        Ok(())
    }
}
