//! Handles many connections at once, but not too many.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use qf_flow::MOST;

use crate::desk::Desk;

/// Everybody who is being served, counted by caller.
pub struct Crowd {
    /// Most places for one caller.
    share: usize,
    busy: Mutex<HashMap<u32, usize>>,
}

/// A place in the crowd. Dropping it makes room for the next one.
struct Place {
    crowd: Arc<Crowd>,
    who: u32,
}

impl Crowd {
    /// Nobody is there yet. One caller gets at most `share` places.
    pub fn new(share: usize) -> Arc<Self> {
        Arc::new(Self {
            share,
            busy: Mutex::default(),
        })
    }

    /// Whether nobody is being served.
    pub fn is_empty(&self) -> bool {
        self.busy().is_empty()
    }

    fn enter(self: &Arc<Self>, who: u32) -> Option<Place> {
        let mut busy = self.busy();
        let total: usize = busy.values().sum();
        let count = busy.get(&who).copied().unwrap_or(0);
        if total >= MOST || count >= self.share {
            return None;
        }
        busy.insert(who, count + 1);
        Some(Place {
            crowd: Arc::clone(self),
            who,
        })
    }

    fn busy(&self) -> MutexGuard<'_, HashMap<u32, usize>> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut busy = self.crowd.busy();
        if let Some(count) = busy.get_mut(&self.who) {
            *count -= 1;
            if *count == 0 {
                busy.remove(&self.who);
            }
        }
    }
}

/// Handles every connection in a thread of its own, forever. `accept` also says
/// who is calling. Whoever finds no place is turned away.
pub fn serve<S: Send + 'static>(
    desk: &Arc<Desk>,
    crowd: &Arc<Crowd>,
    accept: impl Fn() -> io::Result<(S, u32)>,
    handle: fn(&Desk, S),
) {
    loop {
        let Ok((stream, who)) = accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(place) = crowd.enter(who) else {
            desk.refused("refused  a connection: too many at once".to_owned());
            continue;
        };
        let at = Arc::clone(desk);
        // If the server has no room for another thread, only this connection
        // fails.
        let started = Builder::new().spawn(move || {
            handle(&at, stream);
            drop(place);
        });
        if started.is_err() {
            desk.refused("refused  a connection: the server is too busy".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_caller_leaves_room_for_the_others() {
        let crowd = Crowd::new(2);
        let first = crowd.enter(1);
        let second = crowd.enter(1);
        assert!(first.is_some() && second.is_some());
        assert!(crowd.enter(1).is_none());
        assert!(crowd.enter(2).is_some());
        drop(first);
        assert!(crowd.enter(1).is_some());
        drop(second);
        assert!(crowd.is_empty());
    }
}
