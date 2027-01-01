//! The way in from the internet.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::Port;

/// Whoever connects to this port of the server reaches one Cube.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// The port of the server, on all of its addresses.
    pub port: Port,
    /// The Cube that is reached.
    pub cube: Id,
    /// The port at which it listens, of the same kind.
    pub at: NonZeroU16,
    /// Whether the Cube gets to know the address of the visitor, in the form of
    /// the PROXY protocol. Its program has to expect that.
    pub proxy_protocol: bool,
}

impl Entry {
    /// Reads a rule from its parts. `proxy_protocol` is `plain` or `proxy`.
    ///
    /// # Errors
    ///
    /// Fails for a wrong name or port.
    pub fn parse(port: &str, cube: &str, at: &str, proxy_protocol: &str) -> Result<Self, Failure> {
        let what = "the port must be a number from 1 to 65535";
        let cube = Id::parse(cube).or_fail(ErrorCode::Invalid, "invalid Cube name")?;
        if cube.is_internet() || !matches!(proxy_protocol, "plain" | "proxy") {
            let text = "an open port leads to a Cube, plain or with the PROXY protocol";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let port = Port::parse(port)?;
        if port.is_udp() && proxy_protocol == "proxy" {
            let text = "the PROXY protocol belongs to connections, there is none for UDP";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(Self {
            port,
            cube,
            at: at.parse().or_fail(ErrorCode::Invalid, what)?,
            proxy_protocol: proxy_protocol == "proxy",
        })
    }

    /// The port of the Cube, with its kind.
    #[must_use]
    pub const fn inside(&self) -> Port {
        Port::new(self.at, self.port.is_udp())
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "port {} of this server -> {}:{}",
            self.port, self.cube, self.at
        )
    }
}
