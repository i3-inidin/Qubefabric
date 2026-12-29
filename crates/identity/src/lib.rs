//! Gives every run of a Cube an identity of its own.
//!
//! A run creates a new key and asks the [`Issuer`] to confirm it. The issuer
//! binds the key to exactly one server, epoch, service, run, image and server
//! start. After a
//! restart nothing of the old identity fits any more.
//!
//! An identity says who somebody is. It permits nothing.
//!
//! **Not covered yet:** expiry (needs trusted time), withdrawal of a single identity. An
//! identity is bound to one start of the server, so the memory of the issuer needs
//! no protection against being reset to an older state.

mod binding;
mod issuer;
mod remote;

pub use binding::{Binding, Document, Domain, Identity, Request};
pub use issuer::Issuer;
pub use remote::{Issued, obtain};
