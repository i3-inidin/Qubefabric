//! Work that takes longer than anybody wants to wait, such as fetching an image.
//!
//! A process of its own does it, and a note in memory says how far it is. Of each
//! kind there is one at a time.

use std::fs::{self, File, TryLockError};
use std::io::{BufRead, BufReader, Write, stdout};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::process::setsid;
use serde::Serialize;
use serde::de::DeserializeOwned;

const STARTED: &str = "started";

/// One kind of such work.
pub struct Job {
    /// Part of the names of its files.
    pub name: &'static str,
    /// What it does, for messages.
    pub what: &'static str,
}

impl Job {
    /// Lets `qf-runtime` do the work with these words, and does not wait for its
    /// end. The process calls [`Job::enter`] and [`Job::started`].
    pub fn begin(&self, words: &[&str], input: &[u8]) -> Result<(), Failure> {
        let what = &format!("cannot begin: {}", self.what);
        let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, what)?;
        let mut child = Command::new(program)
            .args(words)
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .or_fail(ErrorCode::Unavailable, what)?;
        if let Some(mut stdin) = child.stdin.take() {
            // If it ends early, its answer tells why.
            let _ = stdin.write_all(input);
        }
        let mut answer = String::new();
        if let Some(output) = child.stdout.take() {
            let read = BufReader::new(output).read_line(&mut answer);
            read.or_fail(ErrorCode::UnknownOutcome, what)?;
        }
        // Whoever goes on running has to pick up its end.
        std::thread::spawn(move || child.wait());
        match answer.trim() {
            STARTED => Ok(()),
            "" => Err(Failure::new(ErrorCode::UnknownOutcome, what)),
            reason => Err(Failure::new(ErrorCode::Conflict, reason)),
        }
    }

    /// The process takes the work on. It is its own from then on, and ends with
    /// the returned lock.
    pub fn enter(&self) -> Result<File, Failure> {
        let lock = self.lock().inspect_err(|failure| {
            let _ = writeln!(stdout(), "{failure}");
        })?;
        setsid().or_fail(ErrorCode::Unavailable, self.what)?;
        let _ = fs::remove_file(self.stop_mark());
        Ok(lock)
    }

    /// Whoever has given the order need not wait any longer.
    pub fn started(&self) -> Result<(), Failure> {
        writeln!(stdout(), "{STARTED}").or_fail(ErrorCode::Unavailable, self.what)
    }

    /// Keeps others from doing this work until the result is dropped.
    pub fn lock(&self) -> Result<File, Failure> {
        let file = File::create(self.file("lock")).or_fail(ErrorCode::Unavailable, self.what)?;
        // Somebody may just be looking whether it is held.
        for _ in 0..10 {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => sleep(Duration::from_millis(30)),
                Err(TryLockError::Error(error)) => {
                    return Err(error).or_fail(ErrorCode::Unavailable, self.what);
                }
            }
        }
        let text = format!("this is under way already, please wait: {}", self.what);
        Err(Failure::new(ErrorCode::Conflict, text))
    }

    /// Whether the work is under way.
    pub fn is_running(&self) -> bool {
        File::open(self.file("lock"))
            .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
    }

    /// Asks the process to give up.
    pub fn cancel(&self) -> Result<(), Failure> {
        self.expect_running()?;
        let mark = File::create(self.stop_mark());
        mark.or_fail(ErrorCode::Unavailable, "cannot end it")?;
        Ok(())
    }

    /// Fails if nothing is under way.
    pub fn expect_running(&self) -> Result<(), Failure> {
        if self.is_running() {
            return Ok(());
        }
        let text = format!("this is not under way: {}", self.what);
        Err(Failure::new(ErrorCode::Conflict, text))
    }

    /// Whether the process was asked to give up.
    pub fn is_cancelled(&self) -> bool {
        self.stop_mark().exists()
    }

    /// Fails if it was.
    pub fn go_on(&self) -> Result<(), Failure> {
        if self.is_cancelled() {
            return Err(Failure::new(
                ErrorCode::Conflict,
                "it was ended by a person",
            ));
        }
        Ok(())
    }

    /// Says for others how far it is.
    pub fn note(&self, state: &impl Serialize) -> Result<(), Failure> {
        let data = serde_json::to_vec(state).or_fail(ErrorCode::Invalid, self.what)?;
        store(&self.file("json"), &data).or_fail(ErrorCode::Unavailable, self.what)
    }

    /// The latest note.
    pub fn read<T: DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(&fs::read(self.file("json")).ok()?).ok()
    }

    /// Nothing about it matters any more.
    pub fn forget(&self) {
        let _ = fs::remove_file(self.file("json"));
    }

    fn stop_mark(&self) -> PathBuf {
        self.file("stop")
    }

    fn file(&self, end: &str) -> PathBuf {
        Path::new(RUN).join(format!("{}.{end}", self.name))
    }
}
