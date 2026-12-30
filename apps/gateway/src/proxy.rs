//! Tells a program who its visitor is, in the way common load balancers do: the
//! PROXY protocol, version 2.

use std::net::{IpAddr, SocketAddr};

const SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";
/// Version 2, on behalf of somebody else.
const PASSED_ON: u8 = 0x21;
/// TCP over IPv4 or IPv6.
const SHORT: u8 = 0x11;
const LONG: u8 = 0x21;

/// The words with which a connection from `visitor` to `here` begins.
pub fn introduce(visitor: SocketAddr, here: SocketAddr) -> Vec<u8> {
    let (kind, addresses) = match (visitor.ip().to_canonical(), here.ip().to_canonical()) {
        (IpAddr::V4(visitor), IpAddr::V4(here)) => {
            (SHORT, [visitor.octets(), here.octets()].concat())
        }
        (visitor, here) => (LONG, [long(visitor), long(here)].concat()),
    };
    let mut words = SIGNATURE.to_vec();
    words.extend([PASSED_ON, kind, 0]);
    // At most 36 bytes follow.
    words.push(if kind == SHORT { 12 } else { 36 });
    words.extend(addresses);
    words.extend(visitor.port().to_be_bytes());
    words.extend(here.port().to_be_bytes());
    words
}

fn long(address: IpAddr) -> [u8; 16] {
    match address {
        IpAddr::V4(short) => short.to_ipv6_mapped().octets(),
        IpAddr::V6(long) => long.octets(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visitor_is_introduced_with_both_addresses() {
        let words = introduce(
            "[::ffff:192.0.2.1]:40000".parse().unwrap(),
            "[::ffff:192.0.2.2]:443".parse().unwrap(),
        );
        assert_eq!(words[..12], SIGNATURE);
        assert_eq!(words[12..16], [0x21, 0x11, 0, 12]);
        assert_eq!(
            words[16..],
            [192, 0, 2, 1, 192, 0, 2, 2, 0x9C, 0x40, 1, 0xBB]
        );
        let words = introduce(
            "[2001:db8::1]:1".parse().unwrap(),
            "[2001:db8::2]:2".parse().unwrap(),
        );
        assert_eq!((words[13], words.len()), (0x21, 16 + 36));
    }
}
