//! Who somebody is: accounts, sign-in and sessions.
//!
//! The first administrator is local and needs no external service. They prove
//! themselves with a personal key that only opens with a passphrase. The server
//! knows the public part and never sees the passphrase.
//!
//! **Not covered yet:** passkeys and hardware keys (area 4), further accounts,
//! replacing a lost key, and external identity services.

mod accounts;
mod sessions;

pub use accounts::{Account, Accounts};
pub use sessions::{LONGEST_MINUTES, Session, Sessions};
