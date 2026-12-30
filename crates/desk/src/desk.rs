//! What all threads share.

use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_crypto::ChannelKey;
use qf_flow::link::{Event, say};
use qf_flow::{Amount, Book, Names};
use qf_types::{ErrorCode, Failure};

/// So many refusals are written down in detail within [`WINDOW`]. A program that
/// tries without end must not fill the log.
const REFUSALS: usize = 50;
const WINDOW: Duration = Duration::from_secs(10);

/// Shared by all threads.
pub struct Desk {
    /// Proves this endpoint to others.
    pub key: ChannelKey,
    /// What is permitted and what is open.
    pub book: Arc<Book>,
    names: Mutex<Names>,
    link: Mutex<UnixStream>,
    refusals: Mutex<Refusals>,
}

/// Refusals since the beginning of the current window.
struct Refusals {
    since: Instant,
    noted: usize,
    skipped: usize,
}

impl Desk {
    /// Begins without any permission.
    #[must_use]
    pub fn new(key: ChannelKey, link: UnixStream, book: Arc<Book>) -> Self {
        Self {
            key,
            book,
            names: Mutex::default(),
            link: Mutex::new(link),
            refusals: Mutex::new(Refusals {
                since: Instant::now(),
                noted: 0,
                skipped: 0,
            }),
        }
    }

    /// The addresses known inside of this Cube.
    pub fn names(&self) -> MutexGuard<'_, Names> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the supervisor something.
    ///
    /// # Errors
    ///
    /// Fails if it has gone.
    pub fn tell(&self, event: &Event) -> Result<(), Failure> {
        let link = self.link.lock().unwrap_or_else(PoisonError::into_inner);
        say(&link, event, None)
    }

    /// Leaves a note for the administrator.
    pub fn note(&self, text: String) {
        // Without the supervisor the endpoint is about to end anyway.
        let _ = self.tell(&Event::Note(text));
    }

    /// Leaves a note about a connection that did not come about.
    pub fn refused(&self, text: String) {
        self.sum_up();
        let mut refusals = self.refusals();
        if refusals.noted < REFUSALS {
            refusals.noted += 1;
            drop(refusals);
            self.note(text);
        } else {
            refusals.skipped += 1;
        }
    }

    /// Tells how many refusals were not written down, once there is room again.
    pub fn sum_up(&self) {
        let mut refusals = self.refusals();
        if refusals.since.elapsed() < WINDOW {
            return;
        }
        let skipped = refusals.skipped;
        *refusals = Refusals {
            since: Instant::now(),
            noted: 0,
            skipped: 0,
        };
        drop(refusals);
        if skipped > 0 {
            self.note(format!("skipped  {skipped} more refusals"));
        }
    }

    fn refusals(&self) -> MutexGuard<'_, Refusals> {
        self.refusals.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that a connection is over, and why.
    pub fn note_end(&self, connection: &str, amount: Amount, result: Result<(), Failure>) {
        let Amount { sent, received } = amount;
        let why = match result {
            Ok(()) => String::new(),
            Err(failure) if failure.code() == ErrorCode::Denied => format!(", CUT OFF: {failure}"),
            Err(failure) => format!(", broken off: {failure}"),
        };
        self.note(format!(
            "ended    {connection}, {sent} bytes sent, {received} received{why}"
        ));
    }
}
