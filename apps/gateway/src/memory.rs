//! Remembers which Cube got which address for which name.
//!
//! Permissions name places like `example.org`, but programs connect to addresses.
//! Only what the gateway itself has answered connects the two.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_types::Id;

/// So many addresses are remembered for one Cube, and names for one address.
/// Without a limit in time: many programs ask once and use the address for as
/// long as they run.
const MOST: usize = 4096;
const NAMES: usize = 64;
/// How often a Cube may cause a search for forgotten names.
const PAUSE: Duration = Duration::from_secs(10);

type Known = BTreeMap<IpAddr, BTreeMap<String, Instant>>;

/// The names behind addresses, separately for each Cube.
#[derive(Default)]
pub struct Memory {
    known: Mutex<HashMap<Id, Known>>,
    /// When a Cube last caused a search.
    searched: Mutex<HashMap<Id, Instant>>,
}

impl Memory {
    /// The names for which this Cube got the address.
    pub fn names(&self, cube: &Id, address: IpAddr) -> Vec<String> {
        let all = self.all();
        let names = all.get(cube).and_then(|known| known.get(&address));
        names
            .into_iter()
            .flat_map(BTreeMap::keys)
            .cloned()
            .collect()
    }

    /// Notes that this Cube got or used the address for these names.
    pub fn remember(&self, cube: &Id, address: IpAddr, names: &[String]) {
        let mut all = self.all();
        let known = all.entry(cube.clone()).or_default();
        if known.len() >= MOST && !known.contains_key(&address) {
            make_room(known);
        }
        let of_address = known.entry(address).or_default();
        for name in names {
            if of_address.len() >= NAMES && !of_address.contains_key(name) {
                let oldest = of_address.iter().min_by_key(|(_, since)| **since);
                if let Some(oldest) = oldest.map(|(name, _)| name.clone()) {
                    of_address.remove(&oldest);
                }
            }
            of_address.insert(name.clone(), Instant::now());
        }
    }

    /// Whether this Cube may cause a search now.
    pub fn may_search(&self, cube: &Id) -> bool {
        let mut searched = self.searched.lock().unwrap_or_else(PoisonError::into_inner);
        let due = searched
            .get(cube)
            .is_none_or(|since| since.elapsed() >= PAUSE);
        if due {
            searched.insert(cube.clone(), Instant::now());
        }
        due
    }

    fn all(&self) -> MutexGuard<'_, HashMap<Id, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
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
        let address = IpAddr::from([192, 0, 2, 1]);
        let names = ["example.org".to_owned(), "example.net".to_owned()];
        for name in &names {
            memory.remember(&app, address, std::slice::from_ref(name));
        }
        assert_eq!(memory.names(&app, address).len(), 2);
        assert!(memory.names(&other, address).is_empty());
    }

    #[test]
    fn many_names_can_share_an_address() {
        let memory = Memory::default();
        let app = Id::parse("app").unwrap();
        let address = IpAddr::from([192, 0, 2, 1]);
        for number in 0..200 {
            memory.remember(&app, address, &[format!("{number}.example.org")]);
        }
        let names = memory.names(&app, address);
        assert_eq!(names.len(), NAMES);
        assert!(names.contains(&"199.example.org".to_owned()));
        assert!(memory.may_search(&app) && !memory.may_search(&app));
    }

    #[test]
    fn it_never_grows_without_end() {
        let memory = Memory::default();
        let app = Id::parse("app").unwrap();
        let name = ["example.org".to_owned()];
        let address = |number: u32| IpAddr::from((0x0100_0000_u32 + number).to_be_bytes());
        for number in 0..10_000 {
            memory.remember(&app, address(number), &name);
        }
        assert!(memory.all()[&app].len() <= MOST);
        assert_eq!(memory.names(&app, address(9_999)), name);
    }
}
