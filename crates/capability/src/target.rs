//! Places on the internet.

use std::fmt;
use std::net::Ipv4Addr;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

/// Networks that are not the internet: this computer, private networks, the
/// addresses at which clouds hand out secrets, and the ones used inside of Cubes.
const CLOSED: [(Ipv4Addr, u8); 12] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(168, 63, 129, 16), 32),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

/// Whether an address belongs to the internet.
#[must_use]
pub fn is_public(address: Ipv4Addr) -> bool {
    !CLOSED
        .iter()
        .any(|(network, length)| contains(*network, *length, address))
}

/// Where a Cube may go: a name, all names below one, an address, a range of
/// addresses or `*` for everything, each with a port or for all ports.
///
/// ```
/// use qf_capability::Target;
/// for text in ["*", "*:443", "example.org", "*.example.org:443", "192.0.2.0/24"] {
///     assert_eq!(Target::parse(text).unwrap().to_string(), text);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Target {
    place: Place,
    port: Option<NonZeroU16>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Everywhere,
    Name(String),
    /// All names that end like this. The name itself does not belong to it.
    Below(String),
    Range(Ipv4Addr, u8),
}

impl Target {
    /// Reads a target.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none. A private network is refused as not available
    /// yet.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let (place, port) = match text.rsplit_once(':') {
            None => (text, None),
            Some((place, port)) => {
                let what = "the port of the target must be a number from 1 to 65535";
                (place, Some(port.parse().or_fail(ErrorCode::Invalid, what)?))
            }
        };
        let place = if place == "*" {
            Place::Everywhere
        } else if let Some(range) = range(place) {
            let (first, length) = range?;
            let inside = |(network, size): &(Ipv4Addr, u8)| {
                length >= *size && contains(*network, *size, first)
            };
            if CLOSED.iter().any(inside) {
                let what = format!("the private network {place} as a target");
                return Err(Failure::not_available_yet(&what));
            }
            Place::Range(first, length)
        } else if let Some(name) = place.strip_prefix("*.") {
            Place::Below(host(name)?)
        } else {
            Place::Name(host(place)?)
        };
        Ok(Self { place, port })
    }

    /// Whether a connection to this address is covered. `names` are the names
    /// for which the Cube was told this address.
    #[must_use]
    pub fn covers(&self, address: Ipv4Addr, port: NonZeroU16, names: &[String]) -> bool {
        self.port.is_none_or(|own| own == port)
            && match &self.place {
                Place::Range(network, length) => contains(*network, *length, address),
                _ => names.iter().any(|name| self.names(name)) || self.is_everywhere(),
            }
    }

    /// Whether the Cube needs to know the address of this name.
    #[must_use]
    pub fn names(&self, name: &str) -> bool {
        match &self.place {
            Place::Everywhere => true,
            Place::Name(own) => own == name,
            Place::Below(end) => name
                .strip_suffix(end.as_str())
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            Place::Range(..) => false,
        }
    }

    /// The name, if it is a single one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match &self.place {
            Place::Name(name) => Some(name),
            _ => None,
        }
    }

    /// Whether the address behind a name decides.
    #[must_use]
    pub const fn goes_by_name(&self) -> bool {
        matches!(self.place, Place::Name(_) | Place::Below(_))
    }

    fn is_everywhere(&self) -> bool {
        self.place == Place::Everywhere
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.place {
            Place::Everywhere => f.write_str("*"),
            Place::Name(name) => f.write_str(name),
            Place::Below(name) => write!(f, "*.{name}"),
            Place::Range(address, 32) => write!(f, "{address}"),
            Place::Range(address, length) => write!(f, "{address}/{length}"),
        }?;
        match self.port {
            Some(port) => write!(f, ":{port}"),
            None => Ok(()),
        }
    }
}

impl TryFrom<String> for Target {
    type Error = Failure;

    fn try_from(text: String) -> Result<Self, Failure> {
        Self::parse(&text)
    }
}

impl From<Target> for String {
    fn from(target: Target) -> Self {
        target.to_string()
    }
}

fn contains(network: Ipv4Addr, length: u8, address: Ipv4Addr) -> bool {
    first(address, length) == first(network, length)
}

/// The first address of the network in which this one lies.
fn first(address: Ipv4Addr, length: u8) -> Ipv4Addr {
    let mask = u32::MAX
        .checked_shl(32 - u32::from(length.min(32)))
        .unwrap_or(0);
    Ipv4Addr::from(u32::from(address) & mask)
}

/// Reads an address or a range. `None` if it looks like something else.
fn range(text: &str) -> Option<Result<(Ipv4Addr, u8), Failure>> {
    let (address, length) = text.split_once('/').unwrap_or((text, "32"));
    let address: Ipv4Addr = address.parse().ok()?;
    let length = length.parse().ok().filter(|length| *length <= 32);
    let what = "a range of addresses looks like 192.0.2.0/24";
    let length = length.ok_or_else(|| Failure::new(ErrorCode::Invalid, what));
    Some(length.map(|length| (first(address, length), length)))
}

/// Reads a full name. Names are compared without regard to case.
pub(crate) fn host(text: &str) -> Result<String, Failure> {
    let name = text.strip_suffix('.').unwrap_or(text).to_ascii_lowercase();
    let part = |part: &str| {
        let known = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        (1..=63).contains(&part.len()) && part.bytes().all(known)
    };
    let last = name.rsplit('.').next().unwrap_or_default();
    let complete = name.contains('.')
        && name.len() <= 253
        && name.split('.').all(part)
        && !last.bytes().all(|byte| byte.is_ascii_digit());
    if complete {
        return Ok(name);
    }
    let text = "a target is a full name like example.org, *.example.org, an IPv4 address, a range \
                of them, or * for everything, each with :port if it is meant for one port only";
    Err(Failure::new(ErrorCode::Invalid, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(target: &str, address: &str, port: u16, names: &[&str]) -> bool {
        let names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
        let port = NonZeroU16::new(port).unwrap();
        let target = Target::parse(target).unwrap();
        target.covers(address.parse().unwrap(), port, &names)
    }

    #[test]
    fn a_target_covers_what_it_says_and_nothing_else() {
        assert!(covers("*", "192.0.2.1", 25, &[]));
        assert!(covers("*:443", "192.0.2.1", 443, &[]));
        assert!(!covers("*:443", "192.0.2.1", 80, &[]));
        assert!(covers(
            "Example.org.:443",
            "192.0.2.1",
            443,
            &["example.org"]
        ));
        assert!(!covers(
            "example.org:443",
            "192.0.2.1",
            80,
            &["example.org"]
        ));
        assert!(!covers(
            "example.org",
            "192.0.2.1",
            443,
            &["www.example.org"]
        ));
        assert!(!covers("example.org", "192.0.2.1", 443, &[]));
        assert!(covers(
            "*.example.org",
            "192.0.2.1",
            443,
            &["a.b.example.org"]
        ));
        assert!(!covers("*.example.org", "192.0.2.1", 443, &["example.org"]));
        assert!(!covers(
            "*.example.org",
            "192.0.2.1",
            443,
            &["badexample.org"]
        ));
        assert!(covers("192.0.2.7/24", "192.0.2.200", 1, &[]));
        assert!(!covers("192.0.2.0/24", "192.0.3.1", 1, &["example.org"]));
        assert!(covers("192.0.2.1", "192.0.2.1", 1, &[]));
        assert!(!covers("192.0.2.1", "192.0.2.2", 1, &[]));
    }

    #[test]
    fn whatever_is_no_target_is_refused() {
        for text in [
            "",
            ":",
            ":443",
            "*:0",
            "*:x",
            "example",
            "a..b",
            ".org",
            "*.*.org",
            "1.2.3",
            "192.0.2.0/33",
            "[::1]:443",
            "https://example.org",
            "a b.org",
            "*example.org",
        ] {
            assert!(Target::parse(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn private_networks_are_not_the_internet() {
        for text in [
            "10.0.0.1",
            "192.168.0.0/16",
            "127.0.0.1:80",
            "169.254.169.254",
        ] {
            let failure = Target::parse(text).unwrap_err();
            assert!(failure.is_missing_function(), "{text}");
        }
        for (text, public) in [
            ("1.1.1.1", true),
            ("172.15.0.1", true),
            ("172.31.255.255", false),
            ("100.100.0.1", false),
            ("198.19.0.1", false),
            ("255.255.255.255", false),
        ] {
            assert_eq!(is_public(text.parse().unwrap()), public, "{text}");
        }
    }
}
