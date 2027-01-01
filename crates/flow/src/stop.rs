//! Ends one connection from another thread, even if it is just waiting.

use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::io::Errno;

/// A signal that can be given once and stays given.
#[derive(Debug)]
pub struct Stop {
    given: AtomicBool,
    event: OwnedFd,
}

impl Stop {
    /// Creates a signal that has not been given yet.
    ///
    /// # Errors
    ///
    /// Fails if the process may not open any more files.
    pub fn new() -> Result<Self, Failure> {
        let flags = EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK;
        Ok(Self {
            given: AtomicBool::new(false),
            event: eventfd(0, flags).or_fail(ErrorCode::Exhausted, "too many connections")?,
        })
    }

    /// Gives the signal.
    pub fn give(&self) {
        self.given.store(true, Ordering::SeqCst);
        // Wakes whoever is waiting, now and at any later attempt to wait.
        let _ = rustix::io::write(&self.event, &1_u64.to_ne_bytes());
    }

    /// Whether the signal was given.
    #[must_use]
    pub fn is_given(&self) -> bool {
        self.given.load(Ordering::SeqCst)
    }

    /// Waits until this moment, or until the signal is given.
    pub(crate) fn pause(&self, until: Instant) {
        // The only failure that matters is that the time is over.
        let _ = self.wait(&[], Some(until));
    }

    /// Waits until one of the files is ready, the signal is given or the time is
    /// over. The caller looks for itself what has happened.
    ///
    /// # Errors
    ///
    /// Fails if the time is over.
    pub fn wait(
        &self,
        files: &[(&dyn AsFd, PollFlags)],
        deadline: Option<Instant>,
    ) -> Result<(), Failure> {
        let mut watched = vec![PollFd::new(&self.event, PollFlags::IN)];
        for (file, flags) in files {
            watched.push(PollFd::from_borrowed_fd(file.as_fd(), *flags));
        }
        loop {
            let left = deadline.map(|time| time.saturating_duration_since(Instant::now()));
            let limit = left.map(Timespec::try_from).transpose();
            let limit = limit.or_fail(ErrorCode::Invalid, "time limit")?;
            match poll(&mut watched, limit.as_ref()) {
                Ok(0) => return Err(Failure::new(ErrorCode::Unavailable, "no answer in time")),
                Ok(_) => return Ok(()),
                Err(Errno::INTR) => {}
                Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, "cannot wait"),
            }
        }
    }
}
