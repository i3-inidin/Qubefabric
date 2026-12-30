//! The way in from the internet.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::Id;
use serde::{Deserialize, Serialize};

/// Whoever connects to this TCP port of the server reaches one Cube.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// The port of the server, on all of its addresses.
    pub port: NonZeroU16,
    /// The Cube that is reached.
    pub cube: Id,
    /// The port at which it listens.
    pub at: NonZeroU16,
    /// Whether the Cube gets to know the address of the visitor, in the form of
    /// the PROXY protocol. Its program has to expect that.
    pub proxy_protocol: bool,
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
