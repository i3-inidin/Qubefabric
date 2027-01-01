//! A range of addresses.

use std::fmt;
use std::net::IpAddr;

use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

/// A part of a network, such as `203.0.113.0/24`. A single address is the smallest.
///
/// ```
/// use qf_capability::Net;
/// assert_eq!(Net::parse("192.0.2.7/24").unwrap().to_string(), "192.0.2.0/24");
/// assert_eq!(Net::parse("2001:db8::1").unwrap().to_string(), "2001:db8::1/128");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Net {
    first: IpAddr,
    length: u8,
}

impl Net {
    /// `first` must be the first address of the range.
    pub(crate) const fn new(first: IpAddr, length: u8) -> Self {
        Self { first, length }
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let read = || {
            let (address, length) = match text.split_once('/') {
                Some((address, length)) => (address, Some(length.parse::<u8>().ok()?)),
                None => (text, None),
            };
            let address: IpAddr = address.parse().ok()?;
            let most = if address.is_ipv4() { 32 } else { 128 };
            let length = length.unwrap_or(most);
            (length <= most).then(|| Self {
                first: first(address, length),
                length,
            })
        };
        read().ok_or_else(|| {
            let text = format!("{text:?} is no network. For example: 203.0.113.0/24");
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    /// Reads several of them, with commas or spaces between.
    ///
    /// # Errors
    ///
    /// `Invalid` if one of them is none.
    pub fn list(text: &str) -> Result<Vec<Self>, Failure> {
        let parts = text.split([',', ' ']).filter(|part| !part.is_empty());
        parts.map(Self::parse).collect()
    }

    /// Its first address.
    #[must_use]
    pub const fn first(&self) -> IpAddr {
        self.first
    }

    /// So many bits are the same for all of its addresses.
    #[must_use]
    pub const fn length(&self) -> u8 {
        self.length
    }

    /// Whether it is a single address.
    #[must_use]
    pub const fn is_single(&self) -> bool {
        self.length == if self.first.is_ipv4() { 32 } else { 128 }
    }

    /// Whether all addresses of another range belong to it.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        self.length <= other.length && self.contains(other.first)
    }

    /// Whether an address belongs to it.
    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        address.is_ipv4() == self.first.is_ipv4() && first(address, self.length) == self.first
    }
}

/// The first address of the network in which this one lies.
fn first(address: IpAddr, length: u8) -> IpAddr {
    let gone = |all: u32| all.saturating_sub(u32::from(length));
    match address {
        IpAddr::V4(short) => {
            let mask = u32::MAX.checked_shl(gone(32)).unwrap_or(0);
            IpAddr::V4((u32::from(short) & mask).into())
        }
        IpAddr::V6(long) => {
            let mask = u128::MAX.checked_shl(gone(128)).unwrap_or(0);
            IpAddr::V6((u128::from(long) & mask).into())
        }
    }
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.first, self.length)
    }
}

impl TryFrom<String> for Net {
    type Error = Failure;

    fn try_from(text: String) -> Result<Self, Failure> {
        Self::parse(&text)
    }
}

impl From<Net> for String {
    fn from(net: Net) -> Self {
        net.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_contains_its_addresses() {
        let contains = |net: &str, address: &str| {
            let net = Net::parse(net).unwrap();
            net.contains(address.parse().unwrap())
        };
        assert!(contains("203.0.113.9/24", "203.0.113.200"));
        assert!(!contains("203.0.113.0/24", "203.0.114.1"));
        assert!(contains("0.0.0.0/0", "192.0.2.1"));
        assert!(!contains("0.0.0.0/0", "::1"));
        assert!(contains("2001:db8::/32", "2001:db8:1::1"));
        assert!(contains("::/0", "2001:db8::1"));
        for text in ["", "x", "192.0.2.0/33", "::/129", "192.0.2.0/-1"] {
            assert!(Net::parse(text).is_err(), "accepted {text:?}");
        }
        assert_eq!(Net::list("192.0.2.1, ::1").unwrap().len(), 2);
    }
}
