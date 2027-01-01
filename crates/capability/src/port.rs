//! Ports of TCP and UDP.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

/// A port, for connections (TCP) or for single parcels (UDP).
///
/// ```
/// use qf_capability::Port;
/// for text in ["5432", "53/udp"] {
///     assert_eq!(Port::parse(text).unwrap().to_string(), text);
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct Port {
    number: NonZeroU16,
    udp: bool,
}

/// How a port is stored: as a number, or as a text if it is one of UDP.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Number(NonZeroU16),
    Text(String),
}

impl Port {
    /// A port for connections.
    #[must_use]
    pub const fn tcp(number: NonZeroU16) -> Self {
        Self { number, udp: false }
    }

    /// A port for connections or parcels.
    #[must_use]
    pub const fn new(number: NonZeroU16, udp: bool) -> Self {
        Self { number, udp }
    }

    /// Reads a port.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let (number, udp) = match text.strip_suffix("/udp") {
            Some(number) => (number, true),
            None => (text.strip_suffix("/tcp").unwrap_or(text), false),
        };
        let what = "the port must be a number from 1 to 65535, for UDP with /udp behind it";
        let number = number.parse().or_fail(ErrorCode::Invalid, what)?;
        Ok(Self { number, udp })
    }

    /// Its number.
    #[must_use]
    pub const fn number(self) -> NonZeroU16 {
        self.number
    }

    /// Whether it is one for parcels.
    #[must_use]
    pub const fn is_udp(self) -> bool {
        self.udp
    }

    /// How people call it: `TCP` or `UDP`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        if self.udp { "UDP" } else { "TCP" }
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.number, if self.udp { "/udp" } else { "" })
    }
}

impl TryFrom<Written> for Port {
    type Error = Failure;

    fn try_from(written: Written) -> Result<Self, Failure> {
        match written {
            Written::Number(number) => Ok(Self::tcp(number)),
            Written::Text(text) => Self::parse(&text),
        }
    }
}

impl From<Port> for Written {
    fn from(port: Port) -> Self {
        if port.udp {
            Self::Text(port.to_string())
        } else {
            Self::Number(port.number)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_is_stored_as_people_write_it() {
        for (text, stored) in [("5432", "5432"), ("53/udp", "\"53/udp\"")] {
            let port = Port::parse(text).unwrap();
            assert_eq!(serde_json::to_string(&port).unwrap(), stored);
            assert_eq!(serde_json::from_str::<Port>(stored).unwrap(), port);
        }
        assert_eq!(Port::parse("53/tcp").unwrap().to_string(), "53");
        for text in ["", "0", "65536", "53/sctp", "/udp", "53/udp/udp"] {
            assert!(Port::parse(text).is_err(), "accepted {text:?}");
        }
    }
}
