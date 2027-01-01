//! Which addresses belong to the internet, and which to a network of one's own.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::Net;

const fn short(a: u8, b: u8, c: u8, d: u8, length: u8) -> Net {
    Net::new(IpAddr::V4(Ipv4Addr::new(a, b, c, d)), length)
}

const fn long(a: u16, b: u16, c: u16, h: u16, length: u8) -> Net {
    Net::new(IpAddr::V6(Ipv6Addr::new(a, b, c, 0, 0, 0, 0, h)), length)
}

/// Networks for private use. A rule can name them, `*` does not cover them.
const PRIVATE: [Net; 5] = [
    short(10, 0, 0, 0, 8),
    short(100, 64, 0, 0, 10),
    short(172, 16, 0, 0, 12),
    short(192, 168, 0, 0, 16),
    long(0xfc00, 0, 0, 0, 7),
];

/// Nobody gets there: this computer, the addresses at which clouds hand out
/// secrets, the ones used inside of Cubes, and ways that hide another address.
const CLOSED: [Net; 14] = [
    short(0, 0, 0, 0, 8),
    short(100, 100, 100, 200, 32),
    short(127, 0, 0, 0, 8),
    short(168, 63, 129, 16, 32),
    short(169, 254, 0, 0, 16),
    short(192, 0, 0, 0, 24),
    short(198, 18, 0, 0, 15),
    short(224, 0, 0, 0, 4),
    short(240, 0, 0, 0, 4),
    long(0x2001, 0, 0, 0, 32),
    long(0x2002, 0, 0, 0, 16),
    long(0xfd00, 0xec2, 0, 0x254, 128),
    long(0xfd51, 0x7562, 0x6500, 0, 48),
    long(0xfe80, 0, 0, 0, 10),
];

/// All IPv6 addresses of the internet.
const WORLD: Net = long(0x2000, 0, 0, 0, 3);

fn is_closed(address: IpAddr) -> bool {
    CLOSED.iter().any(|net| net.contains(address))
}

/// Whether an address belongs to the internet.
#[must_use]
pub fn is_public(address: IpAddr) -> bool {
    !is_closed(address) && !is_private(address) && (address.is_ipv4() || WORLD.contains(address))
}

/// Whether an address belongs to a network of one's own.
#[must_use]
pub fn is_private(address: IpAddr) -> bool {
    !is_closed(address) && PRIVATE.iter().any(|net| net.contains(address))
}

/// Whether a range lies in such a network as a whole.
pub(crate) fn lies_private(range: &Net) -> bool {
    PRIVATE.iter().any(|net| net.covers(range))
}

/// Whether nobody gets to any address of this range.
pub(crate) fn lies_closed(range: &Net) -> bool {
    let long = !range.first().is_ipv4();
    CLOSED.iter().any(|net| net.covers(range))
        || long && !lies_private(range) && !WORLD.covers(range) && !range.covers(&WORLD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_has_one_place() {
        for (text, public, private) in [
            ("1.1.1.1", true, false),
            ("172.15.0.1", true, false),
            ("172.31.255.255", false, true),
            ("100.100.0.1", false, true),
            ("100.100.100.200", false, false),
            ("198.19.0.1", false, false),
            ("169.254.169.254", false, false),
            ("255.255.255.255", false, false),
            ("2001:db8::1", true, false),
            ("2001:0:1::1", false, false),
            ("fd12:3456::1", false, true),
            ("fd00:ec2::254", false, false),
            ("fe80::1", false, false),
            ("::1", false, false),
            ("::ffff:10.0.0.1", false, false),
            ("64:ff9b::a00:1", false, false),
        ] {
            let address = text.parse().unwrap();
            let found = (is_public(address), is_private(address));
            assert_eq!(found, (public, private), "{text}");
        }
    }
}
