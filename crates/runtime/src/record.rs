//! The last known state of a Cube on disk.
//!
//! The record alone is never an answer about a running Cube. It holds what is
//! needed to find and recognise the process again.

use std::fs::{self, File};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::cube::{Cube, create_private};
use crate::label::Label;

/// Everything remembered about the latest run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Record {
    /// Increases with every start and is never reset.
    pub(crate) generation: u64,
    /// Random name that no other run on any server ever has.
    pub(crate) instance: String,
    /// Identifies the server start in which this run took place.
    pub(crate) boot: String,
    /// Decides what separates it from the server, and so who can end it.
    #[serde(default)]
    pub(crate) label: Label,
    pub(crate) image: String,
    /// The key that signed the image.
    pub(crate) signer: String,
    /// Short name of this run's identity. Known shortly before the program runs.
    pub(crate) identity: Option<String>,
    /// First user number reserved for this Cube.
    pub(crate) first_user: u32,
    /// The program's user as a number of the server. Known once unpacked.
    pub(crate) user: Option<u32>,
    /// Memory limit with what the boundary itself needs.
    pub(crate) memory_mib: u64,
    pub(crate) stop_signal: i32,
    pub(crate) stop_timeout_seconds: u32,
    pub(crate) phase: Phase,
}

/// How far the run has come.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "name")]
pub(crate) enum Phase {
    /// Being prepared. No process yet.
    Starting,
    /// The program was started.
    #[serde(rename_all = "camelCase")]
    Running {
        pid: i32,
        /// Start time from the kernel. With the number it identifies the
        /// process even if the number is used again later.
        ticks: u64,
        started_at: u64,
    },
    /// The end is proven and everything was cleaned up.
    #[serde(rename_all = "camelCase")]
    Ended { end: End, ended_at: u64 },
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum End {
    /// The program ended itself with this exit code.
    Exit(i32),
    /// A signal ended the program.
    Signal(i32),
    /// It did not do its job any more, so the server has ended it.
    Unhealthy(String),
    /// The start did not succeed.
    StartFailed(String),
    /// The program has ended, but nobody was there to see how.
    Unobserved,
    /// It ended together with the server.
    ServerRestarted,
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exit(code) => write!(f, "exit code {code}"),
            Self::Signal(9) => f.write_str("killed (signal 9)"),
            Self::Signal(signal) => write!(f, "ended by signal {signal}"),
            Self::Unhealthy(reason) => write!(f, "because it did not work: {reason}"),
            Self::StartFailed(reason) => write!(f, "start failed: {reason}"),
            Self::ServerRestarted => f.write_str("the server was restarted"),
            Self::Unobserved => f.write_str("the reason was not observed"),
        }
    }
}

impl Record {
    /// Loads the record, or `None` if the Cube was never started. A damaged
    /// record is an error: guessing could start a Cube twice.
    pub(crate) fn load(cube: &Cube) -> Result<Option<Self>, Failure> {
        let what = format!("state of cube {}", cube.name());
        match fs::read(cube.record_file()) {
            Ok(data) => serde_json::from_slice(&data)
                .map(Some)
                .or_fail(ErrorCode::UnknownOutcome, &what),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).or_fail(ErrorCode::Unavailable, &what),
        }
    }

    /// Replaces the record completely or not at all, even in a power failure.
    pub(crate) fn save(&self, cube: &Cube) -> Result<(), Failure> {
        let target = cube.record_file();
        let draft = target.with_extension("new");
        let write = || -> std::io::Result<()> {
            let data = serde_json::to_vec_pretty(self)?;
            let mut file = create_private(&draft)?;
            file.write_all(&data)?;
            file.sync_all()?;
            fs::rename(&draft, &target)?;
            match target.parent() {
                Some(folder) => File::open(folder)?.sync_all(),
                None => Ok(()),
            }
        };
        write().or_fail(ErrorCode::Unavailable, "cannot store Cube state")
    }

    /// Notes the end of this run.
    pub(crate) fn finish(&mut self, cube: &Cube, end: End) -> Result<(), Failure> {
        self.phase = Phase::Ended {
            end,
            ended_at: now(),
        };
        self.save(cube)
    }
}

/// Seconds since 1970. For display only, never for a decision.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}
