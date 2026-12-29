//! The audit: a record of who did what.
//!
//! Every entry contains the checksum of the previous one. A changed, missing or
//! inserted entry breaks this chain and is reported. An entry about an order is
//! written before the order takes effect.
//!
//! **Limit on a single server:** whoever is root there can replace the complete
//! audit. Only a separate log server protects against that.
//!
//! **Not covered yet:** retention, moving logs, a warning before the disk is
//! full, and a separate log server (area 3 and later).

mod date;
mod entry;
mod remote;
mod store;

pub use date::date;
pub use entry::{Entry, Line, Step};
pub use remote::{Question, Reply, Writer, answer};
pub use store::{Audit, Journal, Reading};
