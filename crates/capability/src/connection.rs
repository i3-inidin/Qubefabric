//! The rule.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

/// One service may open connections to another one on one TCP port. Answers on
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
    pub port: NonZeroU16,
}

impl Connection {
    /// Reads a rule from its parts.
    ///
    /// # Errors
    ///
    /// Fails for wrong names or ports, and if a service would reach itself:
    /// inside of a Cube no permission is needed.
    pub fn parse(from: &str, to: &str, port: &str) -> Result<Self, Failure> {
        let connection = Self {
            from: Id::parse(from).or_fail(ErrorCode::Invalid, "invalid Cube name")?,
            to: Id::parse(to).or_fail(ErrorCode::Invalid, "invalid Cube name")?,
            port: port.parse().or_fail(
                ErrorCode::Invalid,
                "the port must be a number from 1 to 65535",
            )?,
        };
        if connection.from == connection.to {
            let text = "a Cube needs no permission to reach itself";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(connection)
    }
}

impl fmt::Display for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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
        for (from, to, port) in [
            ("app", "app", "5432"),
            ("app", "db", "0"),
            ("app", "db", "65536"),
            ("app", "db", ""),
            ("app", "*", "5432"),
            ("", "db", "5432"),
        ] {
            assert!(
                Connection::parse(from, to, port).is_err(),
                "{from} {to} {port}"
            );
        }
    }
}
