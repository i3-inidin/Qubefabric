//! Who may reach whom, and how that is proven.
//!
//! - A [`Connection`] is the rule: one service may reach another one on one port.
//! - A [`Grant`] is the proof: the local authority confirms for a few minutes
//!   that exactly one run may use exactly one rule.
//! - A [`Pass`] says who somebody is: the identity of a run, and the key of its
//!   endpoint that the run vouches for.
//!
//! A grant is worthless without the pass of the same run, and a pass is
//! worthless without the key that the [channel](qf_crypto::Channel) has proven.
//! Copying either of them gains nothing.
//!
//! What the application may do with the other service is not decided here.

mod connection;
mod grant;
mod pass;

pub use connection::Connection;
pub use grant::{Grant, Sheet};
pub use pass::{Pass, Passport};

/// How long a grant or a pass is good for, in seconds. If nobody can renew
/// them, connections end after this time.
pub const LIFETIME: u64 = 5 * 60;
