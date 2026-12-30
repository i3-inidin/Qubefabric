//! Replaces a Cube by a newer version, and restarts the server, without cutting
//! anybody off.
//!
//! 1. An order is stored as a [job](job). It waits for the maintenance
//!    [window](window), if there is one.
//! 2. Then nobody new is let in. Those who are there may finish, however long that
//!    takes. The window only says when a job may begin.
//! 3. Once a Cube is idle, it is asked to stop. A new version takes its place, or,
//!    before a restart of the server, the next Cube follows. Callers stop before
//!    those they call, see [sequence](sequence).
//!
//! Only a person can cut open connections off or end a program that does not
//! react, and they see beforehand whom that concerns. See [`force()`].

mod job;
mod orders;
mod previews;
mod replace;
mod report;
mod restart;
mod sequence;
mod steps;
mod window;

pub use job::Target;
pub use orders::{cancel, force, order_back, order_restart, order_update, prolong};
pub use previews::{
    preview_back, preview_cancel, preview_force, preview_prolong, preview_restart, preview_update,
    preview_window, revision as job_revision,
};
pub use replace::renew;
pub use report::{Pending, describe, pending};
pub use window::{Window, clear as clear_window, set as set_window, window};

pub(crate) use job::{Job, abandon, held, manifests, refuse_held};
pub(crate) use steps::Upkeep;
