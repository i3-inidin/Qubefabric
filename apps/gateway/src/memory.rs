//! Remembers which Cube got which address for which name.
//!
//! Permissions name places like `example.org`, but programs connect to addresses.
//! Only what the gateway itself has answered connects the two.

use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_types::Id;

/// How long an address counts after it was last asked for or used. Many programs
/// remember addresses longer than they should.
const KEPT: Duration = Duration::from_secs(60 * 60);
/// So many addresses are remembered for one Cube, and names for one address.
const MOST: usize = 4096;
const NAMES: usize = 16;

type Known = BTreeMap<Ipv4Addr, BTreeMap<String, Instant>>;

/// The names behind addresses, separately for each Cube.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<Id, Known>>);

impl Memory {
    /// The names for which this Cube got the address.
    pub fn names(&self, cube: &Id, address: Ipv4Addr) -> Vec<String> {
        let all = self.all();
        let names = all.get(cube).and_then(|known| known.get(&address));
        let names = names.into_iter().flatten();
        names
            .filter(|(_, since)| since.elapsed() < KEPT)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Notes that this Cube got or used the address for these names.
    pub fn remember(&self, cube: &Id, address: Ipv4Addr, names: &[String]) {
        let mut all = self.all();
        let known = all.entry(cube.clone()).or_default();
        if known.len() >= MOST && !known.contains_key(&address) {
            make_room(known);
        }
        let of_address = known.entry(address).or_default();
        for name in names {
            if of_address.len() < NAMES || of_address.contains_key(name) {
                of_address.insert(name.clone(), Instant::now());
            }
        }
    }

    fn all(&self) -> MutexGuard<'_, HashMap<Id, Known>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Forgets the older half.
fn make_room(known: &mut Known) {
    let latest = |names: &BTreeMap<String, Instant>| names.values().max().copied();
    let mut times: Vec<_> = known.values().map(latest).collect();
    times.sort_unstable();
    let middle = times[times.len() / 2];
    known.retain(|_, names| latest(names) > middle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_counts_for_the_cube_that_asked() {
        let memory = Memory::default();
        let (app, other) = (Id::parse("app").unwrap(), Id::parse("other").unwrap());
        let address = Ipv4Addr::new(192, 0, 2, 1);
        let names = ["example.org".to_owned(), "example.net".to_owned()];
        for name in &names {
            memory.remember(&app, address, std::slice::from_ref(name));
        }
        assert_eq!(memory.names(&app, address).len(), 2);
        assert!(memory.names(&other, address).is_empty());
    }

    #[test]
    fn it_never_grows_without_end() {
        let memory = Memory::default();
        let app = Id::parse("app").unwrap();
        let name = ["example.org".to_owned()];
        let address = |number| Ipv4Addr::from(0x0100_0000_u32 + number);
        for number in 0..10_000 {
            memory.remember(&app, address(number), &name);
        }
        assert!(memory.all()[&app].len() <= MOST);
        assert_eq!(memory.names(&app, address(9_999)), name);
    }
}
