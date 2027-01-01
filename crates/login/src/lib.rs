//! Who somebody is: accounts, sign-in and sessions.
//!
//! The first administrator is local and needs no external service. They prove
//! themselves with a personal key that only opens with a passphrase. The server
//! knows the public part and never sees the passphrase.
//!
//! With it, they can add passkeys for the web interface, see [`Passkey`]. Hardware
//! keys count as passkeys as well.
//!
//! An identity service elsewhere can vouch for further people, see [`Service`].

mod accounts;
mod external;
mod passkey;
mod sessions;

pub use accounts::{ADMINISTERING, Account, AccountRecord, Accounts};
pub use external::{External, Group, LOCAL_ROLES, Person, Service, USUAL_MINUTES, nonce};
pub use passkey::Passkey;
pub use sessions::{Factor, LONGEST_MINUTES, Session, SessionKey, Sessions};
