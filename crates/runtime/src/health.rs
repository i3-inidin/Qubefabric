//! Finds out whether the program of a Cube does its job, and not only exists.
//!
//! The manifest says how: a port that answers, a page, or a program in the Cube
//! that looks by itself. Without that, nobody claims anything about it.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddrV4, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use qf_flow::OWN_ADDRESS;
use qf_service::{RUN, store};
use qf_types::{Failure, now, printable};
use serde::{Deserialize, Serialize};

use crate::cube::Cube;
use crate::inside::{Finish, Tail, Visit};
use crate::network;
use crate::quarantine::is_isolated;
use crate::record::Record;
use crate::stop::halt;

/// Until it is ready, somebody may be waiting for it.
const SOON: Duration = Duration::from_secs(2);
/// Most characters of a reason.
const REASON: usize = 300;

/// How to find out whether a Cube works.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    /// It works if this TCP port accepts connections.
    #[serde(default)]
    pub port: Option<u16>,
    /// At the port, this page must be there as well, for example `/health`.
    #[serde(default)]
    pub path: Option<String>,
    /// It works if this program in the Cube ends with exit code 0.
    #[serde(default)]
    pub command: Option<Vec<String>>,
    /// How often to look.
    #[serde(default = "ten")]
    pub every_seconds: u32,
    /// How long one look may take.
    #[serde(default = "five")]
    pub timeout_seconds: u32,
    /// After so many failures in a row it does not work any more.
    #[serde(default = "three")]
    pub failures: u32,
    /// How long it may take to begin with its job.
    #[serde(default = "minute")]
    pub start_seconds: u32,
    /// Whether it is ended then, so that it starts again.
    #[serde(default)]
    pub restart: bool,
}

const fn ten() -> u32 {
    10
}
const fn five() -> u32 {
    5
}
const fn three() -> u32 {
    3
}
const fn minute() -> u32 {
    60
}

/// What the latest look has shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Condition {
    /// It has not begun with its job yet.
    Starting,
    /// It works.
    Healthy,
    /// It does not work.
    Unhealthy,
}

/// How a run is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    /// Name of the run.
    pub instance: String,
    /// How it is.
    pub condition: Condition,
    /// The latest failure, empty if there was none since it last worked.
    pub detail: String,
    /// Since when it has been in this condition.
    pub since: u64,
}

impl std::fmt::Display for Health {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let word = match self.condition {
            Condition::Starting => "not ready yet",
            Condition::Healthy => "healthy",
            Condition::Unhealthy => "does not work",
        };
        if self.detail.is_empty() {
            return f.write_str(word);
        }
        write!(f, "{word}: {}", self.detail)
    }
}

impl Check {
    /// Refuses what makes no sense.
    pub(crate) fn check(&self, starts_again: bool) -> Result<(), String> {
        let within = |name: &str, value: u32, most: u32| {
            if (1..=most).contains(&value) {
                return Ok(());
            }
            Err(format!("health {name} must be between 1 and {most}"))
        };
        within("everySeconds", self.every_seconds, 3600)?;
        within("timeoutSeconds", self.timeout_seconds, 300)?;
        within("failures", self.failures, 100)?;
        within("startSeconds", self.start_seconds, 3600)?;
        let text = match (self.port, &self.path, &self.command) {
            (Some(0), ..) => "health port must be between 1 and 65535",
            (Some(_), Some(path), None) if !is_path(path) => {
                "health path must begin with / and contain no spaces"
            }
            (Some(_), _, None) => "",
            (None, None, Some(command)) if !command.is_empty() => "",
            _ => "health needs either a port, with or without a path, or a command",
        };
        if !text.is_empty() {
            return Err(text.to_owned());
        }
        if self.restart && !starts_again {
            return Err("health restart only works together with restart".to_owned());
        }
        Ok(())
    }

    /// For people.
    pub(crate) fn describe(&self) -> String {
        let how = match (&self.port, &self.path, &self.command) {
            (Some(port), Some(path), _) => format!("port {port} answers with the page {path}"),
            (Some(port), None, _) => format!("port {port} accepts connections"),
            (None, _, command) => format!("{:?} succeeds", command.as_deref().unwrap_or_default()),
        };
        let then = if self.restart {
            ". Otherwise it is ended and starts again"
        } else {
            ""
        };
        format!(
            "{how}, every {} s, after {} failures in a row it does not work{then}",
            self.every_seconds, self.failures
        )
    }

    /// The longest time until it is certain whether a new run works.
    pub(crate) fn patience(&self) -> Duration {
        let last = self.every_seconds + self.timeout_seconds;
        Duration::from_secs((self.start_seconds + last).into())
    }
}

fn is_path(path: &str) -> bool {
    path.starts_with('/') && path.bytes().all(|byte| byte.is_ascii_graphic())
}

/// How the present run of a Cube is doing, if anybody looks.
pub(crate) fn health(cube: &Cube, instance: &str) -> Option<Health> {
    let health: Health = serde_json::from_slice(&fs::read(file(cube)).ok()?).ok()?;
    (health.instance == instance).then_some(health)
}

/// Nobody looks any more.
pub(crate) fn forget(cube: &Cube) {
    let _ = fs::remove_file(file(cube));
}

fn file(cube: &Cube) -> PathBuf {
    Path::new(RUN)
        .join("health")
        .join(format!("{}.json", cube.name()))
}

/// Why a run was ended because it did not work, if it was.
#[derive(Clone, Default)]
pub(crate) struct Verdict(Arc<Mutex<Option<String>>>);

impl Verdict {
    pub(crate) fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn set(&self, reason: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = reason;
    }
}

/// Looks after this run from now on, in a thread of its own. Its first process has
/// this number.
pub(crate) fn accompany(cube: &Cube, record: &Record, process: i32, check: Check) -> Verdict {
    let verdict = Verdict::default();
    let doctor = Doctor {
        instance: cube.instance(record.generation),
        user: record.user,
        cube: cube.clone(),
        check,
        verdict: verdict.clone(),
    };
    // From the first moment on nobody takes it for working.
    doctor.note(Condition::Starting, "");
    spawn(move || {
        let entered = match doctor.check.port {
            // This thread stays in the network of the Cube.
            Some(_) => network::enter(process),
            None => Ok(()),
        };
        match entered {
            Ok(()) => doctor.look_after(),
            Err(failure) => doctor.note(Condition::Unhealthy, &failure.to_string()),
        }
    });
    verdict
}

struct Doctor {
    cube: Cube,
    instance: String,
    user: Option<u32>,
    check: Check,
    verdict: Verdict,
}

impl Doctor {
    fn look_after(&self) {
        let pause = Duration::from_secs(self.check.every_seconds.into());
        let ready_by = Instant::now() + Duration::from_secs(self.check.start_seconds.into());
        let mut condition = Condition::Starting;
        let mut failures = 0;
        loop {
            sleep(match condition {
                Condition::Starting => pause.min(SOON),
                _ => pause,
            });
            if is_isolated(&self.cube) {
                // It is frozen and answers nobody.
                continue;
            }
            // While it finishes its work, it need not do its job.
            if self.cube.asked_file().exists() {
                return;
            }
            let Err(reason) = self.look() else {
                failures = 0;
                if condition != Condition::Healthy {
                    condition = Condition::Healthy;
                    self.note(condition, "");
                }
                continue;
            };
            failures += 1;
            let over = match condition {
                Condition::Starting => Instant::now() >= ready_by,
                Condition::Healthy => failures >= self.check.failures,
                Condition::Unhealthy => false,
            };
            if over {
                condition = Condition::Unhealthy;
                self.note(condition, &reason);
                if self.check.restart && self.end(&reason) {
                    return;
                }
            } else if condition == Condition::Starting {
                self.note(condition, &reason);
            }
        }
    }

    /// Ends the run. Returns whether that was possible.
    fn end(&self, reason: &str) -> bool {
        self.verdict.set(Some(reason.to_owned()));
        let ended = halt(&self.cube, true).is_ok();
        if !ended {
            self.verdict.set(None);
        }
        ended
    }

    fn look(&self) -> Result<(), String> {
        let limit = Duration::from_secs(self.check.timeout_seconds.into());
        let Some(port) = self.check.port else {
            return self.run(limit);
        };
        let deadline = Instant::now() + limit;
        // The same place where others find it.
        let address = SocketAddrV4::new(OWN_ADDRESS, port).into();
        let mut stream = TcpStream::connect_timeout(&address, limit)
            .map_err(|_| format!("port {port} does not accept connections"))?;
        match &self.check.path {
            Some(path) => page(&mut stream, path, deadline)
                .map_err(|reason| format!("port {port}{path} {reason}")),
            None => Ok(()),
        }
    }

    fn run(&self, limit: Duration) -> Result<(), String> {
        let visit = Visit {
            cube: &self.cube,
            instance: &self.instance,
            user: self.user,
            kind: "check",
            words: self.check.command.as_deref().unwrap_or_default(),
            limit,
        };
        let text = |failure: Failure| failure.to_string();
        let (finish, said) = visit.run(Tail::new(REASON), || false).map_err(text)?;
        let said = said.map_or_else(String::new, |tail| tail.text());
        let said = if said.is_empty() {
            String::new()
        } else {
            format!(", {said}")
        };
        match finish {
            Finish::Code(0) => Ok(()),
            Finish::Code(code) => Err(format!("its check ended with exit code {code}{said}")),
            _ => Err(format!("its check took longer than {} s", limit.as_secs())),
        }
    }

    fn note(&self, condition: Condition, detail: &str) {
        let before = health(&self.cube, &self.instance);
        let since = before.filter(|before| before.condition == condition);
        // These words come from the program in the Cube.
        let detail = printable(detail).replace('\n', " ");
        let health = Health {
            instance: self.instance.clone(),
            condition,
            detail: detail.chars().take(REASON).collect(),
            since: since.map_or_else(now, |before| before.since),
        };
        let file = file(&self.cube);
        if let Some(folder) = file.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = store(&file, &serde_json::to_vec(&health).unwrap_or_default());
    }
}

/// Asks for a page. Every answer that is no error will do.
fn page(stream: &mut TcpStream, path: &str, deadline: Instant) -> Result<(), String> {
    let text = |_| "does not answer in time".to_owned();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: qubefabric\r\n\
         Accept: */*\r\nConnection: close\r\n\r\n"
    );
    let left = || {
        Some(
            deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        )
    };
    stream.set_write_timeout(left()).map_err(text)?;
    stream.write_all(request.as_bytes()).map_err(text)?;
    let mut answer = Vec::new();
    let mut buffer = [0; 64];
    while !answer.contains(&b'\n') && answer.len() < 1024 {
        stream.set_read_timeout(left()).map_err(text)?;
        match stream.read(&mut buffer).map_err(text)? {
            0 => break,
            count => answer.extend_from_slice(&buffer[..count]),
        }
    }
    match code(&answer) {
        Some(200..=399) => Ok(()),
        Some(code) => Err(format!("answers with status {code}")),
        None => Err("does not speak HTTP".to_owned()),
    }
}

/// The status in the first line of an answer.
fn code(answer: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(answer);
    let rest = text.strip_prefix("HTTP/1.")?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Check, String> {
        let check: Check = serde_json::from_str(text).map_err(|error| error.to_string())?;
        check.check(true).map(|()| check)
    }

    #[test]
    fn a_check_has_exactly_one_way_to_look() {
        for good in [
            r#"{ "port": 80 }"#,
            r#"{ "port": 80, "path": "/health?full=1" }"#,
            r#"{ "command": ["pg_isready"], "restart": true }"#,
        ] {
            assert!(read(good).is_ok(), "{good}");
        }
        for bad in [
            "{}",
            r#"{ "port": 0 }"#,
            r#"{ "path": "/" }"#,
            r#"{ "port": 80, "path": "health" }"#,
            r#"{ "port": 80, "path": "/a b" }"#,
            r#"{ "port": 80, "command": ["true"] }"#,
            r#"{ "command": [] }"#,
            r#"{ "port": 80, "everySeconds": 0 }"#,
            r#"{ "port": 80, "other": 1 }"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        let check = read(r#"{ "port": 80, "restart": true }"#).unwrap();
        assert!(check.check(false).is_err());
        assert_eq!((check.every_seconds, check.failures), (10, 3));
    }

    #[test]
    fn the_status_is_read_from_the_first_line() {
        assert_eq!(code(b"HTTP/1.1 200 OK\r\nServer: x\r\n"), Some(200));
        assert_eq!(code(b"HTTP/1.0 503\r\n"), Some(503));
        assert_eq!(code(b"SSH-2.0-OpenSSH"), None);
        assert_eq!(code(b""), None);
    }
}
