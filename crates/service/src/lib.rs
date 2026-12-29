//! How the services of one server run and talk to each other.
//!
//! The service `qf-host` is the only one with root rights that keeps running.
//! It starts the others, each with a user number of its own, and hands every
//! one its socket. A service only answers the user numbers it is meant for;
//! the kernel vouches for the number, no password is involved.

mod call;
mod disk;
mod place;
mod process;
mod serve;

pub use call::{Errand, Report, call};
pub use disk::store;
pub use place::{DATA, RUN, Service};
pub use process::enter;
pub use serve::{answer, serve};
