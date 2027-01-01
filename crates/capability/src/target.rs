//! Places on the internet.

use std::fmt;
use std::net::IpAddr;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::{Net, Port};
use crate::place::{is_private, is_public, lies_closed, lies_private};

/// Where a Cube may go: a name, all names below one, an address, a range of
/// addresses or `*` for everything, each with a port or for all ports. It is about
/// connections (TCP), or with `/udp` about single parcels.
///
/// ```
/// use qf_capability::Target;
/// for text in [
///     "*", "*:443", "example.org", "*.example.org:443", "192.0.2.0/24", "2001:db8::/32",
///     "[2001:db8::1]:443", "10.0.0.5:5432", "*:443/udp", "192.0.2.0/24/udp",
/// ] {
///     assert_eq!(Target::parse(text).unwrap().to_string(), text);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Target {
    place: Place,
    port: Option<NonZeroU16>,
    udp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Everywhere,
    Name(String),
    /// All names that end like this. The name itself does not belong to it.
    Below(String),
    Range(Net),
}

impl Target {
    /// Reads a target.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none, or if nobody can be allowed to go there.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let (text, udp) = match text.strip_suffix("/udp") {
            Some(text) => (text, true),
            None => (text, false),
        };
        let (place, port) = split(text);
        let port = port
            .map(|port| {
                let what = "the port of the target must be a number from 1 to 65535";
                port.parse().or_fail(ErrorCode::Invalid, what)
            })
            .transpose()?;
        let place = if place == "*" {
            Place::Everywhere
        } else if let Some(range) = range(place) {
            let range = range?;
            if lies_closed(&range) {
                let text = format!("{place} is no place a Cube can be allowed to go");
                return Err(Failure::new(ErrorCode::Invalid, text));
            }
            Place::Range(range)
        } else if let Some(name) = place.strip_prefix("*.") {
            Place::Below(host(name)?)
        } else {
            Place::Name(host(place)?)
        };
        Ok(Self { place, port, udp })
    }

    /// Whether a connection to this address is covered. `names` are the names
    /// for which the Cube was told this address.
    ///
    /// An address in a private network is only covered by a range that lies in one.
    /// Otherwise whoever decides what a name means could open the way there.
    #[must_use]
    pub fn covers(&self, address: IpAddr, port: Port, names: &[String]) -> bool {
        let other = self.port.is_some_and(|own| own != port.number());
        if other || self.udp != port.is_udp() {
            return false;
        }
        match &self.place {
            Place::Range(range) => {
                let open = is_public(address) || lies_private(range) && is_private(address);
                open && range.contains(address)
            }
            _ => {
                let named = names.iter().any(|name| self.names(name));
                is_public(address) && (named || self.is_everywhere())
            }
        }
    }

    /// Whether it is about single parcels.
    #[must_use]
    pub const fn is_udp(&self) -> bool {
        self.udp
    }

    /// Whether it lies in a private network.
    #[must_use]
    pub fn is_private(&self) -> bool {
        matches!(&self.place, Place::Range(range) if lies_private(range))
    }

    /// Whether it means exactly one port of one address.
    #[must_use]
    pub fn is_exact(&self) -> bool {
        self.port.is_some() && matches!(&self.place, Place::Range(range) if range.is_single())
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
        let place = match &self.place {
            Place::Everywhere => "*".to_owned(),
            Place::Name(name) => name.clone(),
            Place::Below(name) => format!("*.{name}"),
            Place::Range(range) if range.is_single() => range.first().to_string(),
            Place::Range(range) => range.to_string(),
        };
        match self.port {
            Some(port) if place.contains(':') => write!(f, "[{place}]:{port}"),
            Some(port) => write!(f, "{place}:{port}"),
            None => f.write_str(&place),
        }?;
        f.write_str(if self.udp { "/udp" } else { "" })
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

/// Parts a target into place and port. Addresses of IPv6 contain colons themselves,
/// so they stand in brackets in front of a port.
fn split(text: &str) -> (&str, Option<&str>) {
    if let Some((place, rest)) = text.strip_prefix('[').and_then(|text| text.split_once(']')) {
        return match rest.strip_prefix(':') {
            Some(port) => (place, Some(port)),
            None if rest.is_empty() => (place, None),
            // Nothing that could be understood.
            None => (text, None),
        };
    }
    match text.split_once(':') {
        Some((place, port)) if !port.contains(':') => (place, Some(port)),
        _ => (text, None),
    }
}

/// Reads an address or a range. `None` if it looks like something else.
fn range(text: &str) -> Option<Result<Net, Failure>> {
    let address = text.split_once('/').map_or(text, |(address, _)| address);
    address.parse::<IpAddr>().ok()?;
    Some(Net::parse(text))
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
    let text = "a target is a full name like example.org, *.example.org, an address, a range of \
                them like 192.0.2.0/24, or * for everything, each with :port if it is meant for \
                one port only";
    Err(Failure::new(ErrorCode::Invalid, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(target: &str, address: &str, port: u16, names: &[&str]) -> bool {
        let names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
        let port = Port::tcp(NonZeroU16::new(port).unwrap());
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
            "[2001:db8::1]443",
            "2001:db8::/129",
            "127.0.0.1:80",
            "169.254.169.254",
            "198.18.0.0/16",
            "fe80::/10",
            "::/8",
            "https://example.org",
            "a b.org",
            "*example.org",
        ] {
            assert!(Target::parse(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn a_private_network_has_to_be_named() {
        let inside = ["db.example.org"];
        for (target, address, covered) in [
            ("*", "10.0.0.5", false),
            ("db.example.org", "10.0.0.5", false),
            ("0.0.0.0/0", "10.0.0.5", false),
            ("10.0.0.0/8", "10.0.0.5", true),
            ("10.0.0.0/8:5432", "10.0.0.5", true),
            ("10.0.0.0/8:22", "10.0.0.5", false),
            ("10.0.0.0/8", "192.168.0.5", false),
            ("100.64.0.0/10", "100.100.100.200", false),
            ("fd00::/8", "fd12::5", true),
            ("fd00::/8", "fd00:ec2::254", false),
            ("::/0", "fd12::5", false),
            ("::/0", "2001:db8::5", true),
        ] {
            assert_eq!(covers(target, address, 5432, &inside), covered, "{target}");
        }
        let target = |text| Target::parse(text).unwrap();
        assert!(target("10.0.0.5:5432").is_exact() && target("10.0.0.5:5432").is_private());
        assert!(!target("10.0.0.5").is_exact() && !target("10.0.0.0/8:5432").is_exact());
        assert!(!target("0.0.0.0/0").is_private());
        assert!(!covers("*:443/udp", "192.0.2.1", 443, &[]));
        let port = Port::parse("443/udp").unwrap();
        let covers = |text| target(text).covers("192.0.2.1".parse().unwrap(), port, &[]);
        assert!(covers("*:443/udp") && covers("*/udp") && !covers("*:443"));
    }
}
