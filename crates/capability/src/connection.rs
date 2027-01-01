//! The rule.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::Port;

/// One service may open connections to another one on one port. Answers on
/// such a connection are included, connections in the other direction are not.
///
/// It names services and not runs, so it stays valid over restarts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Connection {
    /// The service that opens the connection.
    pub from: Id,
    /// The service that is reached.
    pub to: Id,
    /// The port at which it listens.
    pub port: Port,
}

/// There is only one way to the internet. It has no ports of its own.
const OUTWARD: NonZeroU16 = NonZeroU16::MIN;

impl Connection {
    /// The way of a Cube to the internet gateway. Where it may go from there, an
    /// [`Exit`](crate::Exit) says.
    #[must_use]
    pub fn outward(from: Id, udp: bool) -> Self {
        Self {
            from,
            to: Id::internet(),
            port: Port::new(OUTWARD, udp),
        }
    }

    /// The way of visitors from the internet to a Cube. An
    /// [`Entry`](crate::Entry) says through which port they come.
    #[must_use]
    pub fn inward(to: Id, port: Port) -> Self {
        Self {
            from: Id::internet(),
            to,
            port,
        }
    }

    /// Reads a rule from its parts.
    ///
    /// # Errors
    ///
    /// Fails for wrong names or ports, and if a service would reach itself:
    /// inside of a Cube no permission is needed. The internet has rules of its
    /// own.
    pub fn parse(from: &str, to: &str, port: &str) -> Result<Self, Failure> {
        let connection = Self {
            from: Id::parse(from).or_fail(ErrorCode::Invalid, "invalid Cube name")?,
            to: Id::parse(to).or_fail(ErrorCode::Invalid, "invalid Cube name")?,
            port: Port::parse(port)?,
        };
        if connection.from.is_internet() || connection.to.is_internet() {
            let text = "the internet is no Cube, see: qf internet allow, qf port open";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        if connection.from == connection.to {
            let text = "a Cube needs no permission to reach itself";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(connection)
    }
}

impl fmt::Display for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.to.is_internet() {
            let udp = if self.port.is_udp() { " (UDP)" } else { "" };
            return write!(f, "{} -> internet{udp}", self.from);
        }
        write!(f, "{} -> {}:{}", self.from, self.to, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_complete_or_refused() {
        let rule = Connection::parse("app", "db", "5432").unwrap();
        assert_eq!(rule.to_string(), "app -> db:5432");
        let rule = Connection::parse("app", "dns", "53/udp").unwrap();
        assert_eq!(rule.to_string(), "app -> dns:53/udp");
        for (from, to, port) in [
            ("app", "app", "5432"),
            ("app", "db", "0"),
            ("app", "db", "65536"),
            ("app", "db", ""),
            ("app", "*", "5432"),
            ("", "db", "5432"),
            ("app", "internet", "443"),
            ("internet", "app", "443"),
        ] {
            assert!(
                Connection::parse(from, to, port).is_err(),
                "{from} {to} {port}"
            );
        }
    }
}
