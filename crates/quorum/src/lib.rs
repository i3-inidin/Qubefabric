//! Confirms the state that all permissions depend on: who may sign in, whose
//! signatures count for images, and which Cubes may reach each other.
//!
//! On a single server, the local authority [`Authority`] does this alone. It
//! compares its file with a counter that only ever goes up and lies outside of
//! the disk, in the security chip (TPM). If a backup or a snapshot brings an
//! older file back, a removed account or key would be valid again. The counter
//! gives that away, and nothing is confirmed any more.
//!
//! For every start of a Cube, it signs a [`Standing`]: which state is in force on
//! which server. The file is compared with the counter each time.
//!
//! **Limits:** without a chip there is no such protection, and the state says
//! so. The chip of a virtual machine helps only if it is not reset together with
//! the disk. Whoever is root can start over at any time.
//!
//! **Not covered yet:** several servers, which confirm each other's state.

mod authority;
mod people;
mod remote;
mod standing;
mod state;
mod tpm;
mod ways;

pub use authority::{Authority, Counter, relies_on_counter};
pub use remote::{Question, Registry, Reply, change, read, sheet, standing};
pub use standing::Standing;
pub use state::{Change, State};
pub use tpm::TpmCounter;
