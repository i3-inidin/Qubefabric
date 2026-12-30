//! Handles many connections at once, but not too many.

use std::collections::HashMap;
use std::hash::Hash;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Builder;
use std::time::Duration;

use crate::desk::Desk;

/// Everybody who is being served, counted by caller.
pub struct Crowd<K> {
    /// Places for all together.
    most: usize,
    /// Most places for one caller.
    share: fn(&K) -> usize,
    busy: Mutex<HashMap<K, usize>>,
}

/// A place in the crowd. Dropping it makes room for the next one.
pub struct Seat<K: Hash + Eq + Copy> {
    crowd: Arc<Crowd<K>>,
    who: K,
}

impl<K: Hash + Eq + Copy> Crowd<K> {
    /// Nobody is there yet.
    #[must_use]
    pub fn new(most: usize, share: fn(&K) -> usize) -> Arc<Self> {
        Arc::new(Self {
            most,
            share,
            busy: Mutex::new(HashMap::new()),
        })
    }

    /// Whether nobody is being served.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.busy().is_empty()
    }

    /// Takes a place, if there is one left for this caller.
    #[must_use]
    pub fn enter(self: &Arc<Self>, who: K) -> Option<Seat<K>> {
        let mut busy = self.busy();
        let total: usize = busy.values().sum();
        let count = busy.get(&who).copied().unwrap_or(0);
        if total >= self.most || count >= (self.share)(&who) {
            return None;
        }
        busy.insert(who, count + 1);
        Some(Seat {
            crowd: Arc::clone(self),
            who,
        })
    }

    fn busy(&self) -> MutexGuard<'_, HashMap<K, usize>> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<K: Hash + Eq + Copy> Drop for Seat<K> {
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

/// Handles every connection in a thread of its own, until `accept` returns
/// `None`. It also says who is calling. Whoever finds no place is turned away.
pub fn serve<S, K>(
    desk: &Arc<Desk>,
    crowd: &Arc<Crowd<K>>,
    accept: impl Fn() -> Option<io::Result<(S, K)>>,
    handle: impl Fn(&Desk, S) + Send + Sync + 'static,
) where
    S: Send + 'static,
    K: Hash + Eq + Copy + Send + Sync + 'static,
{
    let handle = Arc::new(handle);
    while let Some(accepted) = accept() {
        let Ok((stream, who)) = accepted else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(seat) = crowd.enter(who) else {
            desk.refused("refused  a connection: too many at once".to_owned());
            continue;
        };
        let (at, handle) = (Arc::clone(desk), Arc::clone(&handle));
        // If the server has no room for another thread, only this connection
        // fails.
        let started = Builder::new().spawn(move || {
            handle(&at, stream);
            drop(seat);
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
        let crowd = Crowd::new(3, |who| if *who == 9 { 3 } else { 2 });
        let first = crowd.enter(1);
        let second = crowd.enter(1);
        assert!(first.is_some() && second.is_some());
        assert!(crowd.enter(1).is_none());
        let third = crowd.enter(2);
        assert!(third.is_some());
        assert!(crowd.enter(3).is_none());
        drop((first, third));
        assert!(crowd.enter(1).is_some());
        let special = (crowd.enter(9), crowd.enter(9));
        assert!(special.0.is_some() && special.1.is_some());
        drop((second, special));
        assert!(crowd.is_empty());
    }
}
