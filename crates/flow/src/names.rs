//! Names and addresses inside of a Cube.
//!
//! Addresses exist only within one Cube and only so that ordinary programs can
//! connect. They prove nothing and permit nothing. Every other service gets one
//! of its own, so that a program can tell its callers apart.

use std::net::Ipv4Addr;

use qf_types::Id;
use serde::{Deserialize, Serialize};

/// The other services, `198.18.0.1` and up. This range is reserved for closed
/// test networks and never used on the internet.
pub const SERVICES: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 0);
/// The Cube itself. Not a loopback address: many programs trust everybody who
/// comes from there, and connections from other Cubes must not profit from that.
pub const OWN_ADDRESS: Ipv4Addr = Ipv4Addr::new(198, 19, 0, 1);
/// Where the Cube asks for names.
pub const RESOLVER: Ipv4Addr = Ipv4Addr::new(198, 19, 0, 53);

/// The addresses given out so far. A name keeps its address as long as the run
/// lasts, because programs remember addresses. Therefore the supervisor of the
/// run keeps this list, not the endpoint, which may have to be replaced.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Names(Vec<Id>);

impl Names {
    /// Gives a new service the next free address. If there is none left, the
    /// service stays without one.
    pub fn learn(&mut self, name: &Id) {
        if !self.0.contains(name) && self.0.len() < usize::from(u16::MAX) {
            self.0.push(name.clone());
        }
    }

    /// The address of a service, if it has one.
    #[must_use]
    pub fn address(&self, name: &Id) -> Option<Ipv4Addr> {
        let index = self.0.iter().position(|known| known == name)?;
        let [high, low] = u16::try_from(index + 1).ok()?.to_be_bytes();
        let [first, second, ..] = SERVICES.octets();
        Some(Ipv4Addr::new(first, second, high, low))
    }

    /// The service that has this address.
    #[must_use]
    pub fn name(&self, address: Ipv4Addr) -> Option<&Id> {
        let [first, second, high, low] = address.octets();
        let ours = SERVICES.octets()[..2] == [first, second];
        let number = usize::from(u16::from_be_bytes([high, low]));
        ours.then(|| self.0.get(number.checked_sub(1)?))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_service_keeps_an_address_of_its_own() {
        let mut names = Names::default();
        let (db, web) = (Id::parse("db").unwrap(), Id::parse("web").unwrap());
        assert_eq!(names.address(&db), None);
        names.learn(&db);
        let first = names.address(&db).unwrap();
        names.learn(&web);
        names.learn(&db);
        let second = names.address(&web).unwrap();
        assert_ne!(first, second);
        assert_eq!(names.address(&db), Some(first));
        assert_eq!(names.name(first), Some(&db));
        assert_eq!(names.name(second), Some(&web));
        for address in [SERVICES, OWN_ADDRESS, RESOLVER, Ipv4Addr::LOCALHOST] {
            assert_eq!(names.name(address), None, "{address}");
        }
    }
}
