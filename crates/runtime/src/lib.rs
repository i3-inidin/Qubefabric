//! Starts exactly one bound instance of a Cube, observes and stops it.
//!
//! Three rules shape this module:
//!
//! - **No start without a manifest.** It says what the Cube may use.
//! - **The real state counts.** Every answer about a Cube is derived from the
//!   process itself, not only from what was written down earlier.
//! - **A timeout is not an end.** Stopping only succeeds once the end of this
//!   very process has been proven through its handle.
//!
//! **Not covered yet:** identity, signatures, permissions and audit (steps 1.3
//! and 1.4), network (area 2) and volumes (area 3).

mod bundle;
mod cube;
mod log;
mod manifest;
mod process;
mod record;
mod runc;
mod seccomp;
mod spec;
mod start;
mod status;
mod stop;
mod supervise;
mod unpack;
mod user;

pub use cube::Cube;
pub use manifest::Manifest;
pub use start::start;
pub use status::{Report, State, status};
pub use stop::{Stopped, stop};
pub use supervise::supervise;
