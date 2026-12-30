//! In which order the Cubes of a server stop.
//!
//! Whoever calls stops before whom they call. An application thus can finish its
//! work with its database while nobody new comes in from outside.

use std::collections::{BTreeMap, BTreeSet};

use qf_types::Id;

/// The Cubes that can stop next, each with those it stops together with.
///
/// `callers` names for every running Cube who needs it: who says so in the
/// manifest, and who has an open connection to it. If Cubes need each other in a
/// circle, they stop together.
pub(super) fn next(callers: &BTreeMap<Id, BTreeSet<Id>>) -> BTreeMap<Id, BTreeSet<Id>> {
    let above = |cube: &Id| (cube.clone(), reach(cube, callers));
    let all: BTreeMap<Id, BTreeSet<Id>> = callers.keys().map(above).collect();
    // Everybody who depends on it is part of the same circle.
    let ready = |cube: &Id, above: &BTreeSet<Id>| {
        let needs_it = |other: &Id| all.get(other).is_some_and(|theirs| theirs.contains(cube));
        above.iter().all(needs_it)
    };
    all.iter()
        .filter(|(cube, above)| ready(cube, above))
        .map(|(cube, circle)| (cube.clone(), circle.clone()))
        .collect()
}

/// All running Cubes that need this one, also by way of others.
fn reach(cube: &Id, callers: &BTreeMap<Id, BTreeSet<Id>>) -> BTreeSet<Id> {
    let mut found = BTreeSet::new();
    let mut open = vec![cube];
    while let Some(next) = open.pop() {
        for caller in callers.get(next).into_iter().flatten() {
            if callers.contains_key(caller) && found.insert(caller.clone()) {
                open.push(caller);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each word is `caller>called` or the name of a Cube alone.
    fn stop(words: &str) -> Vec<String> {
        let id = |name| Id::parse(name).unwrap();
        let mut callers: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
        for word in words.split(' ') {
            let mut names = word.split('>').map(id);
            let (first, second) = (names.next().unwrap(), names.next());
            callers.entry(first.clone()).or_default();
            if let Some(called) = second {
                callers.entry(called).or_default().insert(first);
            }
        }
        next(&callers).keys().map(Id::to_string).collect()
    }

    #[test]
    fn the_outermost_stop_first() {
        assert_eq!(stop("web>app app>db job"), ["job", "web"]);
        assert_eq!(stop("app>db"), ["app"]);
        assert_eq!(stop("db"), ["db"]);
    }

    #[test]
    fn a_circle_stops_together_but_only_after_its_callers() {
        assert_eq!(stop("web>app app>db db>app"), ["web"]);
        assert_eq!(stop("app>db db>app app>cache"), ["app", "db"]);
    }
}
