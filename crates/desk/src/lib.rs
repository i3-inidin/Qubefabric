//! What the endpoint of a Cube and the gateway to the internet have in common.
//!
//! Both start without any permission, get new ones from their supervisor every
//! minute and end together with it. Both receive the endpoints of others, and
//! handle every connection in a thread of its own.

mod crowd;
mod desk;
mod guest;
mod work;

pub use crowd::{Crowd, serve};
pub use desk::Desk;
pub use guest::receive;
pub use work::{Place, finish, halls, obey, open, watch};
