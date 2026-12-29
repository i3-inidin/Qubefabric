//! Names and addresses inside of a Cube.
//!
//! Addresses exist only within one Cube and only so that ordinary programs can
//! connect. They prove nothing and permit nothing. Every other service gets one
//! of its own, so that a program can tell its callers apart.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use qf_types::Id;

/// The other services, `198.18.0.1` and up. This range is reserved for closed
/// test networks and never used on the internet.
pub const SERVICES: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 0);
/// The Cube itself. Not a loopback address: many programs trust everybody who
/// comes from there, and connections from other Cubes must not profit from that.
pub const OWN_ADDRESS: Ipv4Addr = Ipv4Addr::new(198, 19, 0, 1);
/// Where the Cube asks for names.
pub const RESOLVER: Ipv4Addr = Ipv4Addr::new(198, 19, 0, 53);

/// The addresses given out so far. A name keeps its address as long as the
/// endpoint runs, because programs remember addresses.
#[derive(Debug, Default)]
pub struct Names {
    numbers: HashMap<Id, u16>,
    names: Vec<Id>,
}

impl Names {
    /// The address of a service. A new one gets the next free address, `None`
    /// means that there is none left.
    pub fn address(&mut self, name: &Id) -> Option<Ipv4Addr> {
        let number = if let Some(number) = self.numbers.get(name) {
            *number
        } else {
            let number = u16::try_from(self.names.len() + 1).ok()?;
            self.names.push(name.clone());
            self.numbers.insert(name.clone(), number);
            number
        };
        let [high, low] = number.to_be_bytes();
        let [first, second, ..] = SERVICES.octets();
        Some(Ipv4Addr::new(first, second, high, low))
    }

    /// The service that has this address.
    #[must_use]
    pub fn name(&self, address: Ipv4Addr) -> Option<&Id> {
        let [first, second, high, low] = address.octets();
        let ours = SERVICES.octets()[..2] == [first, second];
        let number = usize::from(u16::from_be_bytes([high, low]));
        ours.then(|| self.names.get(number.checked_sub(1)?))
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
        let first = names.address(&db).unwrap();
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
