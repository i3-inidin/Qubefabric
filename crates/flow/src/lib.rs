//! Carries connections from the application in one Cube to the one in another.
//!
//! Each side has an endpoint, and each endpoint decides for itself:
//!
//! 1. The endpoint of the caller looks up its own permission in the [`Book`].
//! 2. Both open an encrypted channel and [greet](greeting) each other. The other
//!    endpoint checks who is calling and what they are allowed to do, and then
//!    looks into its own book.
//! 3. Only then data [flows](carry), until one side ends it or a book says stop.
//!
//! A book is renewed every minute. What it no longer permits ends at once, also
//! if it is running. A book nobody renews expires and then permits nothing.
//!
//! The way to the internet leads through a gateway. It is an endpoint like the
//! others and is told inside of the channel where to [go](gate).
//!
//! **Not covered yet:** UDP, several servers, looking into the content.

mod book;
mod carry;
mod dial;
pub mod dns;
mod door;
pub mod gate;
pub mod greeting;
mod line;
pub mod link;
mod names;
mod pace;
mod parcel;
mod rights;
mod stop;

pub use book::{Book, Direction, MOST, Outside, PER_SERVICE, Ticket, WITH_INTERNET};
pub use carry::{Amount, carry, carry_after};
pub use dial::{dial, dial_out, doubt, keep_alive, knock};
pub use door::{Bar, Caller, Door, Opening};
pub use names::{Names, OWN_ADDRESS, RESOLVER, SERVICES};
pub use pace::limit_pace;
pub use parcel::{Hall, Talk, carry_parcels, carry_talk, open_hall, speak, speak_out};
pub use rights::Rights;
pub use stop::Stop;

/// The endpoint takes over the connections of the application here, on the
/// loopback device of the Cube. The application cannot use these ports.
pub const TAKEOVER_PORT: u16 = 15001;
/// The endpoint answers questions for names here.
pub const NAMES_PORT: u16 = 15053;
/// The endpoint takes over single parcels (UDP) here, if the Cube may send any.
pub const PARCELS_PORT: u16 = 15002;
