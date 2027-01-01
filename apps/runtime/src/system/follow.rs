//! Runs programs of the system and tells others how far they are.

use std::io::{BufRead, BufReader, pipe};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::{Deserialize, Serialize};

use super::JOB;

/// So many lines are kept to explain a failure.
const LAST: usize = 15;
const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// How far the present or latest work is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct State {
    /// What exactly, for people.
    pub(super) about: String,
    pub(super) started: u64,
    pub(super) ended: Option<u64>,
    /// What is done, for people.
    pub(super) detail: String,
    pub(super) failure: Option<String>,
}

/// Tells others about the work.
pub(super) struct Progress {
    pub(super) state: State,
    told: Instant,
}

impl Progress {
    pub(super) fn new(about: String) -> Result<Self, Failure> {
        let state = State {
            about,
            started: now(),
            ended: None,
            detail: "beginning".to_owned(),
            failure: None,
        };
        JOB.note(&state)?;
        let told = Instant::now();
        Ok(Self { state, told })
    }

    /// Says what comes next.
    pub(super) fn say(&mut self, detail: &str) -> Result<(), Failure> {
        detail.clone_into(&mut self.state.detail);
        self.told = Instant::now();
        JOB.note(&self.state)
    }

    /// Runs a program to its end. `count` says of each line whether it stands for
    /// one more step. Only with `may_stop` a person can end it.
    pub(super) fn follow(
        &mut self,
        mut command: Command,
        may_stop: bool,
        count: impl Fn(&str) -> bool,
    ) -> Result<(), Failure> {
        let what = format!("cannot run {}", command.get_program().display());
        let (reader, writer) = pipe().or_fail(ErrorCode::Unavailable, &what)?;
        let other = writer.try_clone().or_fail(ErrorCode::Unavailable, &what)?;
        command.stdin(Stdio::null()).stdout(writer).stderr(other);
        let child = command.spawn();
        // It holds the other end of the pipe, which would never close.
        drop(command);
        let mut child = child.or_fail(ErrorCode::Unavailable, &what)?;
        let detail = self.state.detail.clone();
        let (mut last, mut steps) = (Vec::new(), 0);
        for line in BufReader::new(reader).split(b'\n') {
            let Ok(line) = line else { break };
            let line = String::from_utf8_lossy(&line).trim_end().to_owned();
            steps += u32::from(count(&line));
            if last.len() == LAST {
                last.remove(0);
            }
            last.push(line);
            if may_stop && JOB.is_cancelled() {
                let _ = child.kill();
            }
            if steps > 0 && self.told.elapsed() > Duration::from_secs(1) {
                self.say(&format!("{detail}, {steps} parts are done"))?;
            }
        }
        let status = child.wait().or_fail(ErrorCode::UnknownOutcome, &what)?;
        if may_stop {
            JOB.go_on()?;
        }
        if status.success() {
            return Ok(());
        }
        let text = format!("{detail}:\n{}", last.join("\n"));
        Err(Failure::new(ErrorCode::Unavailable, text))
    }
}

/// A program that gets nothing from the environment of this one.
pub fn program(path: &str) -> Command {
    let mut command = Command::new(path);
    command
        .env_clear()
        .env("PATH", PATH)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null());
    command
}

/// What a program says that is quickly done.
pub fn answer(mut command: Command) -> Result<String, Failure> {
    let what = format!("cannot run {}", command.get_program().display());
    let output = command.output().or_fail(ErrorCode::Unavailable, &what)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("{what}: {}", reason.trim());
    Err(Failure::new(ErrorCode::Unavailable, text))
}
