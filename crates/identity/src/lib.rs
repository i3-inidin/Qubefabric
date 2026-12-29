//! Gives every run of a Cube an identity of its own.
//!
//! A run creates a new key and asks the [`Issuer`] to confirm it. The issuer
//! binds the key to exactly one Cube, run, image and server start. After a
//! restart nothing of the old identity fits any more.
//!
//! An identity says who somebody is. It permits nothing.
//!
//! **Not covered yet:** expiry (needs trusted time), withdrawal (area 2) and
//! protection against resetting the whole server to an older state (needs the
//! counter of a security chip, step 1.5).

mod binding;
mod issuer;

pub use binding::{Binding, Identity, Request};
pub use issuer::Issuer;
