//! Who may reach whom, and how that is proven.
//!
//! - A [`Connection`] is the rule: one service may reach another one on one port.
//! - A [`Grant`] is the proof: the local authority confirms for a few minutes
//!   that exactly one run may use exactly one rule.
//! - A [`Pass`] says who somebody is: the identity of a run, and the key of its
//!   endpoint that the run vouches for.
//!
//! - An [`Exit`] says where a Cube may go on the internet, an [`Entry`] which
//!   port of the server leads to a Cube. A [`Site`] is a website.
//!
//! A grant is worthless without the pass of the same run, and a pass is
//! worthless without the key that the [channel](qf_crypto::Channel) has proven.
//! Copying either of them gains nothing.
//!
//! What the application may do with the other service is not decided here.

mod connection;
mod entry;
mod exit;
mod grant;
mod manner;
mod net;
mod pass;
mod place;
mod port;
mod site;
mod target;

pub use connection::Connection;
pub use entry::Entry;
pub use exit::Exit;
pub use grant::{Grant, Sheet};
pub use manner::{Branch, Manner, Wanted};
pub use net::Net;
pub use pass::{Pass, Passport};
pub use place::{is_private, is_public};
pub use port::Port;
pub use site::Site;
pub use target::Target;

/// How long a grant or a pass is good for, in seconds. If nobody can renew
/// them, connections end after this time.
pub const LIFETIME: u64 = 5 * 60;
