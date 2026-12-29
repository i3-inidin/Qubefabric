//! Common types used in every contract between Qubefabric modules.
//!
//! A value of these types is well formed, nothing more. An [`Id`] is not a
//! permission and a [`Digest`] is not a verified image. Checks of that kind
//! belong to the module that owns the rule.

mod counter;
mod date;
mod digest;
mod error;
mod failure;
mod id;
mod text;

pub use counter::{Generation, Revision};
pub use date::{date, now};
pub use digest::Digest;
pub use error::ErrorCode;
pub use failure::{Failure, OrFail};
pub use id::Id;
pub use text::{is_visible, printable, quoted};

/// Why a text or number could not be turned into one of the common types.
///
/// The rejected input is not part of the error, so it cannot leak into logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed(pub(crate) &'static str);

impl std::fmt::Display for Malformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Malformed {}
