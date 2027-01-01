//! Runs a further program inside of a running Cube, within the same boundary and
//! with the same variables and limits as its own program.

use std::fs;
use std::io::{PipeReader, Read, Write, pipe};
use std::os::unix::fs::fchown;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::cube::Cube;
use crate::group::contains;
use crate::{given, runc};

/// How often to look whether it has ended.
const INTERVAL: Duration = Duration::from_millis(50);
/// How long it may take to react when it is asked to end.
const GRACE: Duration = Duration::from_secs(5);
/// How long its last words may take.
const REST: Duration = Duration::from_secs(2);

/// What is to run.
pub(crate) struct Visit<'a> {
    pub(crate) cube: &'a Cube,
    /// Name of the present run.
    pub(crate) instance: &'a str,
    /// The program's user as a number of the server.
    pub(crate) user: Option<u32>,
    /// Tells this kind of visit from others that happen at the same time.
    pub(crate) kind: &'a str,
    /// Program and arguments.
    pub(crate) words: &'a [String],
    /// How long it may take.
    pub(crate) limit: Duration,
}

/// How it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finish {
    /// By itself, with this exit code.
    Code(i32),
    /// It took too long.
    TooLong,
    /// Somebody did not want to wait.
    Cancelled,
}

impl Visit<'_> {
    /// Runs it and waits for its end. Everything it says goes to `sink`, which is
    /// returned unless something still holds on to it.
    ///
    /// # Errors
    ///
    /// Fails if it could not be started at all.
    pub(crate) fn run<S: Write + Send + 'static>(
        &self,
        sink: S,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<(Finish, Option<S>), Failure> {
        let what = "cannot run a program in the Cube";
        let (reader, writer) = pipe().or_fail(ErrorCode::Unavailable, what)?;
        // Like for its own program: some open their output a second time by name.
        fchown(&writer, self.user, None).or_fail(ErrorCode::Unavailable, what)?;
        let config = self.describe()?;
        let number = config.with_extension("pid");
        let child = runc::execute(self.cube, self.instance, &config, &number, writer);
        let result = child.and_then(|mut child| {
            let rest = listen(reader, sink);
            let finish = self.wait(&mut child, &number, is_cancelled);
            finish.map(|finish| (finish, rest.recv_timeout(REST).ok()))
        });
        for file in [config, number] {
            let _ = fs::remove_file(file);
        }
        result
    }

    /// The same as for the program of the Cube, with other words.
    fn describe(&self) -> Result<PathBuf, Failure> {
        let what = "configuration of the Cube";
        let config = fs::read(self.cube.bundle().join("config.json"));
        let config = config.or_fail(ErrorCode::Unavailable, what)?;
        let config: Value = serde_json::from_slice(&config).or_fail(ErrorCode::Invalid, what)?;
        let mut process = config["process"].clone();
        process["args"] = json!(self.words);
        process["terminal"] = false.into();
        let name = format!("{}.{}", self.cube.name(), self.kind);
        given::keep_config(&name, process.to_string().as_bytes())
            .or_fail(ErrorCode::Unavailable, what)
    }

    fn wait(
        &self,
        child: &mut Child,
        number: &std::path::Path,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<Finish, Failure> {
        let what = "cannot watch a program in the Cube";
        let deadline = Instant::now() + self.limit;
        loop {
            if let Some(status) = child.try_wait().or_fail(ErrorCode::UnknownOutcome, what)? {
                return Ok(Finish::Code(status.code().unwrap_or(-1)));
            }
            let cancelled = is_cancelled();
            if cancelled || Instant::now() >= deadline {
                self.end(child, number);
                return Ok(if cancelled {
                    Finish::Cancelled
                } else {
                    Finish::TooLong
                });
            }
            sleep(INTERVAL);
        }
    }

    /// Asks it to end, and ends it if it does not react.
    fn end(&self, child: &mut Child, number: &std::path::Path) {
        // The runtime passes the signal on.
        let _ = kill_process(Pid::from_child(child), Signal::TERM);
        let deadline = Instant::now() + GRACE;
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            sleep(INTERVAL);
        }
        let inner = fs::read_to_string(number).ok();
        let inner = inner.and_then(|text| text.trim().parse::<i32>().ok());
        // Only what certainly belongs to this run.
        if let Some(inner) = inner.filter(|&inner| contains(self.instance, inner))
            && let Some(inner) = Pid::from_raw(inner)
        {
            let _ = kill_process(inner, Signal::KILL);
        }
        sleep(INTERVAL);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Passes on what it says, until the last one that could say something is gone.
fn listen<S: Write + Send + 'static>(mut reader: PipeReader, mut sink: S) -> Receiver<S> {
    let (done, rest) = sync_channel(1);
    spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(count) = reader.read(&mut buffer) {
            if count == 0 {
                break;
            }
            // A full disk does not keep the program from working.
            let _ = sink.write_all(&buffer[..count]);
        }
        let _ = sink.flush();
        let _ = done.send(sink);
    });
    rest
}

/// Keeps only the last bytes that were written to it.
pub(crate) struct Tail {
    data: Vec<u8>,
    most: usize,
}

impl Tail {
    pub(crate) const fn new(most: usize) -> Self {
        Self {
            data: Vec::new(),
            most,
        }
    }

    /// As text. What is no text is replaced.
    pub(crate) fn text(&self) -> String {
        let start = self.data.len().saturating_sub(self.most);
        String::from_utf8_lossy(&self.data[start..])
            .trim_end()
            .to_owned()
    }
}

impl Write for Tail {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.data.extend_from_slice(data);
        // Not with every single byte.
        if self.data.len() > 2 * self.most {
            self.data.drain(..self.data.len() - self.most);
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_is_kept() {
        let mut tail = Tail::new(4);
        for part in ["ab", "cdefgh", "ij\n"] {
            tail.write_all(part.as_bytes()).unwrap();
        }
        assert_eq!(tail.text(), "hij");
        assert!(tail.data.len() <= 8);
    }
}
