//! What is permitted now, and what is open because of it.

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use qf_capability::Connection;
use qf_types::{ErrorCode, Failure, Id};

use crate::{Rights, Stop};

/// Most connections of one endpoint, in both directions together.
pub const MOST: usize = 1024;
/// Most of them with one other service in one direction, so that nobody can use
/// up all places alone.
pub const PER_SERVICE: usize = 256;
/// How long to wait until ended connections are really gone.
const PATIENCE: Duration = Duration::from_secs(3);

/// Seen from the Cube this endpoint belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The own application opened the connection.
    Out,
    /// Another one did.
    In,
}

/// Decides about every connection of one endpoint.
///
/// It starts empty and then permits nothing.
#[derive(Default)]
pub struct Book {
    pages: Mutex<Pages>,
    changed: Condvar,
}

#[derive(Default)]
struct Pages {
    rights: Option<Arc<Rights>>,
    open: BTreeMap<u64, Open>,
    next: u64,
}

struct Open {
    connection: Connection,
    direction: Direction,
    stop: Arc<Stop>,
}

/// An open connection in the book. Dropping it says that the connection is gone.
pub struct Ticket {
    book: Arc<Book>,
    number: u64,
}

impl Book {
    /// Replaces the rights and ends all connections they do not cover. Returns
    /// how many that were, once they are gone.
    ///
    /// # Errors
    ///
    /// `UnknownOutcome` if one of them does not go away. The caller then has to
    /// end the whole endpoint.
    pub fn renew(&self, rights: Rights, now: u64) -> Result<usize, Failure> {
        let mut pages = self.pages();
        pages.rights = Some(Arc::new(rights));
        self.settle(pages, now)
    }

    /// Ends everything if the time of the rights is over.
    ///
    /// # Errors
    ///
    /// See [`Book::renew`].
    pub fn expire(&self, now: u64) -> Result<usize, Failure> {
        self.settle(self.pages(), now)
    }

    /// Ends what the rights do not cover. The lock is held from the change of the
    /// rights on, so that nobody acts on earlier ones.
    fn settle(&self, mut pages: MutexGuard<'_, Pages>, now: u64) -> Result<usize, Failure> {
        pages.rights = pages.rights.take().filter(|rights| !rights.is_over(now));
        let rights = pages.rights.clone();
        let covered = |open: &Open| {
            let rights = rights.as_deref();
            rights.is_some_and(|rights| covers(rights, &open.connection, open.direction))
        };
        let affected: Vec<u64> = pages
            .open
            .iter()
            .filter(|(_, open)| !covered(open))
            .map(|(number, open)| {
                open.stop.give();
                *number
            })
            .collect();
        let left = |pages: &mut Pages| affected.iter().any(|n| pages.open.contains_key(n));
        let (pages, _) = self
            .changed
            .wait_timeout_while(pages, PATIENCE, left)
            .unwrap_or_else(PoisonError::into_inner);
        if affected.iter().any(|n| pages.open.contains_key(n)) {
            let text = "a withdrawn connection does not end";
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        }
        Ok(affected.len())
    }

    /// The rights in force.
    ///
    /// # Errors
    ///
    /// `Unavailable` if there are none.
    pub fn rights(&self, now: u64) -> Result<Arc<Rights>, Failure> {
        let rights = self.pages().rights.clone();
        rights.filter(|rights| !rights.is_over(now)).ok_or_else(|| {
            let text = "the local authority has not confirmed any permissions lately";
            Failure::new(ErrorCode::Unavailable, text)
        })
    }

    /// The service of this name, if it may be reached at all.
    #[must_use]
    pub fn reachable(&self, name: &str) -> Option<Id> {
        let rights = self.pages().rights.clone()?;
        rights.knows(name).cloned()
    }

    /// Enters a connection if it is permitted at this moment. From here on
    /// `stop` is given as soon as that changes.
    ///
    /// # Errors
    ///
    /// `Denied` without a permission, `Exhausted` if there are too many.
    pub fn enter(
        self: &Arc<Self>,
        connection: &Connection,
        direction: Direction,
        stop: &Arc<Stop>,
        now: u64,
    ) -> Result<Ticket, Failure> {
        // Under one lock: no withdrawal can slip in between.
        let mut pages = self.pages();
        let rights = pages.rights.as_ref();
        let permitted = rights
            .is_some_and(|rights| !rights.is_over(now) && covers(rights, connection, direction));
        if !permitted {
            return Err(Failure::new(ErrorCode::Denied, "not allowed"));
        }
        if pages.open.len() >= MOST {
            let text = format!("more than {MOST} connections at once");
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        let same = |open: &&Open| {
            open.direction == direction
                && open.connection.from == connection.from
                && open.connection.to == connection.to
        };
        if pages.open.values().filter(same).count() >= PER_SERVICE {
            let text = format!("more than {PER_SERVICE} connections between the two at once");
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        let number = pages.next;
        pages.next += 1;
        let open = Open {
            connection: connection.clone(),
            direction,
            stop: Arc::clone(stop),
        };
        pages.open.insert(number, open);
        Ok(Ticket {
            book: Arc::clone(self),
            number,
        })
    }

    /// Whether no connection is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages().open.is_empty()
    }

    fn pages(&self) -> MutexGuard<'_, Pages> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn covers(rights: &Rights, connection: &Connection, direction: Direction) -> bool {
    let own = rights.service();
    match direction {
        Direction::Out => {
            connection.from == *own && rights.grant(&connection.to, connection.port).is_some()
        }
        Direction::In => connection.to == *own && rights.admits(&connection.from, connection.port),
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.book.pages().open.remove(&self.number);
        self.book.changed.notify_all();
    }
}
