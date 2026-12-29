//! What all threads of an endpoint share.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use qf_capability::Connection;
use qf_crypto::ChannelKey;
use qf_flow::link::{Event, say};
use qf_flow::{Amount, Book, MOST, Names};
use qf_types::{ErrorCode, Failure};

/// Shared by all threads.
pub struct Desk {
    /// Proves this endpoint to others.
    pub key: ChannelKey,
    /// What is permitted and what is open.
    pub book: Arc<Book>,
    names: Mutex<Names>,
    link: Mutex<UnixStream>,
}

impl Desk {
    /// Begins without any permission.
    pub fn new(key: ChannelKey, link: UnixStream) -> Self {
        Self {
            key,
            book: Arc::default(),
            names: Mutex::default(),
            link: Mutex::new(link),
        }
    }

    /// The addresses known inside of this Cube.
    pub fn names(&self) -> MutexGuard<'_, Names> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the supervisor something.
    pub fn tell(&self, event: &Event) -> Result<(), Failure> {
        let link = self.link.lock().unwrap_or_else(PoisonError::into_inner);
        say(&link, event)
    }

    /// Leaves a note for the administrator.
    pub fn note(&self, text: String) {
        // Without the supervisor the endpoint is about to end anyway.
        let _ = self.tell(&Event::Note(text));
    }

    /// Notes that a connection is over, and why.
    pub fn note_end(&self, connection: &Connection, amount: Amount, result: Result<(), Failure>) {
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

/// Handles every connection in a thread of its own, forever. As many may be
/// waiting for a decision as may be open.
pub fn serve<S: Send + 'static>(
    desk: &Arc<Desk>,
    accept: impl Fn() -> io::Result<S>,
    handle: fn(&Desk, S),
) {
    let busy = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok(stream) = accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let place = Place::take(&busy);
        if place.number > MOST {
            continue;
        }
        let desk = Arc::clone(desk);
        std::thread::spawn(move || {
            handle(&desk, stream);
            drop(place);
        });
    }
}

/// Counts the connections being handled.
struct Place {
    busy: Arc<AtomicUsize>,
    number: usize,
}

impl Place {
    fn take(busy: &Arc<AtomicUsize>) -> Self {
        Self {
            number: busy.fetch_add(1, Ordering::Relaxed) + 1,
            busy: Arc::clone(busy),
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.busy.fetch_sub(1, Ordering::Relaxed);
    }
}
