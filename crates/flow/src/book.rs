//! What is permitted now, and what is open because of it.

use std::collections::BTreeMap;
use std::net::SocketAddrV4;
use std::num::NonZeroU16;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use qf_capability::Connection;
use qf_types::{ErrorCode, Failure, Id};

use crate::{Bar, Caller, Door, Rights, Stop};

/// Most connections of one endpoint, in both directions together.
pub const MOST: usize = 1024;
/// Most of them with one other service in one direction, so that nobody can use
/// up all places alone.
pub const PER_SERVICE: usize = 256;
/// The same if many hide behind one name: on the way to the internet and from the
/// Cube that receives the visitors of websites.
pub const WITH_INTERNET: usize = 768;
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

/// The end of a connection that lies outside of this platform. Only the gateway
/// has such connections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outside {
    /// A Cube goes to this address. It was told the address for these names.
    To(SocketAddrV4, Vec<String>),
    /// A visitor has come through this port of the server.
    Through(NonZeroU16),
}

/// Decides about every connection of one endpoint.
///
/// It starts empty and then permits nothing.
pub struct Book {
    most: usize,
    share: usize,
    pages: Mutex<Pages>,
    changed: Condvar,
}

#[derive(Default)]
struct Pages {
    rights: Option<Arc<Rights>>,
    door: Door,
    open: BTreeMap<u64, Open>,
    next: u64,
}

struct Open {
    connection: Connection,
    direction: Direction,
    outside: Option<Outside>,
    stop: Arc<Stop>,
}

/// An open connection in the book. Dropping it says that the connection is gone.
pub struct Ticket {
    book: Arc<Book>,
    number: u64,
}

impl Default for Book {
    /// The book of a Cube.
    fn default() -> Self {
        Self::new(MOST, PER_SERVICE)
    }
}

impl Book {
    /// An empty book for at most this many connections, and so many of them with
    /// one other service in one direction.
    #[must_use]
    pub fn new(most: usize, share: usize) -> Self {
        Self {
            most,
            share,
            pages: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    /// Continues with this number. An endpoint that replaces another one must
    /// not use its numbers again.
    #[must_use]
    pub fn counting_from(self, number: u64) -> Self {
        self.pages().next = number;
        self
    }

    /// Replaces the rights and ends all connections they do not cover, and those
    /// the door names. Returns how many that were, once they are gone.
    ///
    /// # Errors
    ///
    /// `UnknownOutcome` if one of them does not go away. The caller then has to
    /// end the whole endpoint.
    pub fn renew(&self, rights: Rights, door: Door, now: u64) -> Result<usize, Failure> {
        let mut pages = self.pages();
        pages.rights = Some(Arc::new(rights));
        pages.door = door;
        self.settle(pages, now)
    }

    /// Who has open connections to this service. The gateway to the internet
    /// names everybody it carries something for.
    #[must_use]
    pub fn callers(&self) -> Vec<Caller> {
        let pages = self.pages();
        let own = pages.rights.as_ref().map(|rights| rights.service().clone());
        let gateway = own.is_some_and(|own| own.is_internet());
        let mut callers: BTreeMap<&Id, Vec<u64>> = BTreeMap::new();
        for (number, open) in &pages.open {
            let from = match open.direction {
                Direction::In => &open.connection.from,
                Direction::Out if gateway => &open.connection.to,
                Direction::Out => continue,
            };
            callers.entry(from).or_default().push(*number);
        }
        let callers = callers.into_iter();
        callers
            .map(|(from, numbers)| Caller {
                from: from.clone(),
                numbers,
            })
            .collect()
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
        let cut = std::mem::take(&mut pages.door.cut);
        let barred = pages.door.bar == Bar::All;
        let covered = |number: &u64, open: &Open| {
            let rights = rights.as_deref();
            let rights = rights.filter(|_| !barred && !cut.contains(number));
            rights.is_some_and(|rights| {
                let outside = open.outside.as_ref();
                covers(rights, &open.connection, open.direction)
                    && outside.is_none_or(|outside| rights.permits(&open.connection, outside))
            })
        };
        let affected: Vec<u64> = pages
            .open
            .iter()
            .filter(|(number, open)| !covered(number, open))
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
        if pages.door.bar != Bar::None {
            let text = "it is cut off, see: qf cube status";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        if direction == Direction::In && !pages.door.admits(&connection.from) {
            let text = "it is about to be stopped and takes no new connections";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let most = self.most;
        if pages.open.len() >= most {
            let text = format!("more than {most} connections at once");
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        let same = |open: &&Open| {
            open.direction == direction
                && open.connection.from == connection.from
                && open.connection.to == connection.to
        };
        let ends = [&connection.from, &connection.to];
        let many = |end: &&Id| end.is_internet() || **end == Id::ingress();
        let share = if ends.iter().any(many) {
            self.share.max(WITH_INTERNET)
        } else {
            self.share
        };
        if pages.open.values().filter(same).count() >= share {
            let text = format!("more than {share} connections between the two at once");
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        let number = pages.next;
        pages.next += 1;
        let open = Open {
            connection: connection.clone(),
            direction,
            outside: None,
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

impl Ticket {
    /// Says where the connection leads outside of this platform. From here on it
    /// ends as soon as that is no longer permitted.
    ///
    /// # Errors
    ///
    /// `Denied` if it is not permitted now.
    pub fn leads(&self, outside: Outside) -> Result<(), Failure> {
        let mut pages = self.book.pages();
        let rights = pages.rights.clone();
        let open = pages.open.get_mut(&self.number);
        let permitted = open.filter(|open| {
            let rights = rights.as_deref();
            rights.is_some_and(|rights| rights.permits(&open.connection, &outside))
        });
        let open = permitted.ok_or_else(|| Failure::new(ErrorCode::Denied, "not allowed"))?;
        open.outside = Some(outside);
        Ok(())
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.book.pages().open.remove(&self.number);
        self.book.changed.notify_all();
    }
}
