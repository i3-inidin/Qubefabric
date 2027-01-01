//! The audit: a record of who did what.
//!
//! Every entry contains the checksum of the previous one. A changed, missing or
//! inserted entry breaks this chain and is reported. An entry about an order is
//! written before the order takes effect.
//!
//! **Limit on a single server:** whoever is root there can replace the complete
//! audit. Only a separate log server protects against that.
//!
//! Entries can be sent to one, see [`Audit::after`].

mod entry;
mod expire;
mod place;
mod remote;
mod store;

pub use entry::{Entry, Line, Step};
pub use place::location;
pub use remote::{Question, Reply, Writer, after, answer, expire, move_to, probe};
pub use store::{Audit, Journal, Reading};
