//! The services, their user numbers and their places.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Everything that must survive a restart of the server.
pub const DATA: &str = "/var/lib/qubefabric-prototype";
/// Sockets and everything else that ends with the server.
pub const RUN: &str = "/run/qubefabric-prototype";

/// Last block of the numbers reserved for Cubes. No Cube ever gets it.
const FIRST_USER: u32 = 0x7FFF_0000;

/// A service of this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// Starts the others and runs the helper with root rights.
    Host,
    /// Talks to administrators and decides about their orders.
    Api,
    /// Writes the audit.
    Audit,
    /// Issues identities to runs of Cubes.
    Issuer,
    /// Confirms accounts and trusted keys.
    Local,
}

impl Service {
    /// The services that `qf-host` starts.
    pub const STARTED: [Self; 4] = [Self::Audit, Self::Issuer, Self::Local, Self::Api];

    /// Name of the program.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Host => "qf-host",
            Self::Api => "qf-api",
            Self::Audit => "qf-audit",
            Self::Issuer => "qf-issuer",
            Self::Local => "qf-local",
        }
    }

    /// User and group number. They have no entry in `/etc/passwd`: nobody can
    /// sign in with them, and nothing has to be removed later.
    #[must_use]
    pub const fn user(self) -> u32 {
        match self {
            Self::Host => 0,
            Self::Api => FIRST_USER + 1,
            Self::Audit => FIRST_USER + 2,
            Self::Issuer => FIRST_USER + 3,
            Self::Local => FIRST_USER + 4,
        }
    }

    /// Where it listens.
    #[must_use]
    pub fn socket(self) -> PathBuf {
        Path::new(RUN).join(format!("{}.sock", self.short()))
    }

    /// The folder only this service can open, if it keeps anything.
    #[must_use]
    pub fn data(self) -> Option<PathBuf> {
        match self {
            Self::Host | Self::Api => None,
            Self::Audit | Self::Issuer | Self::Local => Some(Path::new(DATA).join(self.short())),
        }
    }

    /// How long a caller waits for an answer. Stopping a Cube may take as long
    /// as its manifest says, so `qf-host` gets all the time it needs.
    pub(crate) const fn patience(self) -> Option<Duration> {
        match self {
            Self::Host => None,
            _ => Some(Duration::from_secs(30)),
        }
    }

    fn short(self) -> &'static str {
        self.name().trim_start_matches("qf-")
    }
}
