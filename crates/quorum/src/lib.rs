//! Confirms the state that all permissions depend on: who may sign in, and
//! whose signatures count for images.
//!
//! On a single server, the local authority [`Authority`] does this alone. It
//! compares its file with a counter that only ever goes up and lies outside of
//! the disk, in the security chip (TPM). If a backup or a snapshot brings an
//! older file back, a removed account or key would be valid again. The counter
//! gives that away, and nothing is confirmed any more.
//!
//! **Limits:** without a chip there is no such protection, and the state says
//! so. The chip of a virtual machine helps only if it is not reset together with
//! the disk. Whoever is root can start over at any time.
//!
//! **Not covered yet:** several servers, which confirm each other's state.

mod authority;
mod remote;
mod state;
mod tpm;

pub use authority::{Authority, Counter};
pub use remote::{Question, Registry, change, read};
pub use state::{Change, State};
pub use tpm::{DEVICE, TpmCounter};
