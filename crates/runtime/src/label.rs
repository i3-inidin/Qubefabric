//! Protection labels and the boundary that each of them requires.

use serde::{Deserialize, Serialize};

/// How much protection the data of a Cube needs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Label {
    /// Public or uncritical data. The Cube shares the kernel of the server.
    #[default]
    L1,
    /// Internal data. The Cube has a kernel of its own, a program in user space.
    /// What the program of the image asks a kernel for never reaches that of the
    /// server directly.
    L2,
}

impl Label {
    /// What separates the Cube from the server, for people.
    #[must_use]
    pub const fn boundary(self) -> &'static str {
        match self {
            Self::L1 => "it shares the kernel of the server",
            Self::L2 => "it has a kernel of its own (gVisor)",
        }
    }

    /// Memory in MiB that the boundary itself needs in addition to the program.
    pub(crate) const fn own_memory(self) -> u64 {
        match self {
            Self::L1 => 0,
            Self::L2 => 64,
        }
    }

    /// Highest number of processes and threads that the server sees.
    pub(crate) const fn threads(self, processes: u32) -> u32 {
        match self {
            Self::L1 => processes,
            // Its kernel uses several of them for each process of the program, and
            // some for itself.
            Self::L2 => processes.saturating_mul(4).saturating_add(256),
        }
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
        })
    }
}
